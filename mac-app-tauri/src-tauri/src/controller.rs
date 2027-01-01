use crate::audio::desktop::{AudioState, DesktopSink};
use crate::audio::routes::{self, Catalog, Selection, Target};
use crate::audio::{self, AudioSink, SinkStats};
use crate::config::{self, AppConfig};
use crate::history::{self, HistoryEntry};
use crate::identity;
use crate::keyinject::{
    accessibility_trusted, install_fn_release_tap, request_accessibility, InjectMode, KeyInjector,
};
use crate::pairing::Pairing;
use crate::power::{status_keeps_awake, IdleSleepGuard};
use crate::relay::{Registration, RelayClient, RelayClientOptions, RelayEvent};
use crate::secrets;
use crate::storage::SystemKeychain;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::tray;
use serde::Serialize;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};

const MAX_EVENTS: usize = 50;

#[derive(Debug, Clone, Serialize)]
pub struct CommandError {
    pub code: String,
    pub message: String,
}

impl CommandError {
    fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UiEvent {
    pub at: i64,
    pub level: String,
    pub message: String,
}

/// 系统能力和实际资源状态。前端不猜平台，也不把空实现当作可用服务。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Capabilities {
    /// 空列表表示只传音，不提供按键或辅助功能操作。
    pub dictation_modes: &'static [&'static str],
    /// 能否由本程序创建和清理虚拟麦克风。
    pub managed_microphone: bool,
    /// 菜单栏入口实际创建成功后才标记可用。
    pub tray: &'static str,
    /// 电源锁按实际获取结果区分空闲、持有和失败。
    pub keep_awake: &'static str,
}

impl Default for Capabilities {
    fn default() -> Self {
        let mac = cfg!(target_os = "macos");
        Self {
            dictation_modes: if mac { &["hold", "double"] } else { &[] },
            managed_microphone: cfg!(target_os = "linux"),
            tray: if cfg!(any(target_os = "macos", target_os = "windows")) {
                "unavailable"
            } else {
                "unsupported"
            },
            keep_awake: "idle",
        }
    }
}

fn require_fn() -> Result<(), CommandError> {
    if cfg!(target_os = "macos") {
        Ok(())
    } else {
        Err(CommandError::new("unsupported", "当前平台不支持 Fn 联动"))
    }
}

fn platform_label() -> &'static str {
    match std::env::consts::OS {
        "macos" => "Mac",
        "windows" => "Windows",
        "linux" => "Linux",
        _ => "电脑",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppState {
    /// 同一进程内的状态版本，防止旧命令结果覆盖后到的新事件。
    pub revision: u64,
    pub capabilities: Capabilities,
    pub status: String,
    pub detail: String,
    /// fatal 事件的机器可读代码（如 cert-changed）；前端据此渲染专用恢复 UI
    pub fatal_code: String,
    pub server: String,
    pub personal: bool,
    pub remote_allowed: bool,
    pub name: String,
    pub audio_device: String,
    /// 服务器密码是否已设置（密码本身永不进入 AppState）
    pub password_set: bool,
    /// 断线自动重连开关（默认开）
    pub auto_reconnect: bool,
    pub peer_name: String,
    /// 由手机 TALK 帧驱动，手动放下 Fn 不会结束手机传音。
    pub talking: bool,
    pub fn_held: bool,
    /// 只有本次按住确实启动了双击操作，松手时才能触发第二次。
    #[serde(skip)]
    double_started: bool,
    pub dictation_enabled: bool,
    pub dictation_mode: String,
    pub fn_accessibility_granted: bool,
    pub audio_frames: u64,
    pub audio_bytes: u64,
    pub dropped_audio_frames: u64,
    pub audio_error: String,
    /// 本机输出状态独立于中继、手机按住与本地 Fn。
    pub audio: AudioState,
    pub events: Vec<UiEvent>,
}

impl AppState {
    fn from_config(config: &AppConfig, password_set: bool) -> Self {
        Self {
            revision: 0,
            capabilities: Capabilities::default(),
            status: "stopped".to_string(),
            detail: String::new(),
            fatal_code: String::new(),
            server: config.server.clone(),
            personal: config::personal(&config.server),
            remote_allowed: config.remote_allowed,
            name: config.name.clone(),
            audio_device: config.audio_device.clone(),
            password_set,
            auto_reconnect: config.auto_reconnect,
            peer_name: String::new(),
            talking: false,
            fn_held: false,
            double_started: false,
            dictation_enabled: config.dictation_enabled,
            dictation_mode: config.dictation_mode.clone(),
            fn_accessibility_granted: accessibility_trusted(),
            audio_frames: 0,
            audio_bytes: 0,
            dropped_audio_frames: 0,
            audio_error: String::new(),
            audio: AudioState::default(),
            events: Vec::new(),
        }
    }

    /// 个人配对关闭后，重启不能通过自动连接重新开启授权。
    fn should_connect_on_startup(&self) -> bool {
        !self.personal || self.remote_allowed
    }

    /// 重复的 TALK-on 不能重新按下手动释放的 Fn。释放失败时允许 TALK-off 再试。
    fn update_talking(&mut self, on: bool) -> Option<InjectMode> {
        let changed = self.talking != on;
        self.talking = on;
        let mode = InjectMode::parse(&self.dictation_mode);
        let retry_release = !on && mode == InjectMode::Hold && self.fn_held;
        (self.dictation_enabled
            && self
                .capabilities
                .dictation_modes
                .contains(&self.dictation_mode.as_str())
            && (changed || retry_release))
            .then_some(mode)
    }
}

/// Tauri 与无 UI relay 核心之间的编排层；内部凭据永远不进入 AppState。
pub struct AppController {
    config_dir: std::path::PathBuf,
    config: Mutex<AppConfig>,
    state: Mutex<AppState>,
    /// 服务器密码哈希（原文只在 Keychain/回退文件中）
    password_hash: Mutex<String>,
    history_lock: Mutex<()>,
    lifecycle_lock: Mutex<()>,
    client: Mutex<Option<Arc<RelayClient>>>,
    /// 每条连接独占实际音频入口，旧线程不能更新新入口的快照。
    audio: Mutex<Option<Arc<DesktopSink>>>,
    /// 只保留最近一次只读枚举，切换时再次校验。
    catalog: Mutex<Catalog>,
    thread: Mutex<Option<JoinHandle<()>>>,
    app: Mutex<Option<AppHandle>>,
    /// 中继连接活跃期间持有，阻止系统空闲休眠（允许显示器休眠）
    idle_sleep_guard: Mutex<Option<IdleSleepGuard>>,
    injector: Arc<KeyInjector>,
    inject_warned: std::sync::atomic::AtomicBool,
}

impl AppController {
    pub fn new() -> Result<Self, CommandError> {
        let config_dir = config::config_dir()
            .map_err(|error| CommandError::new("config-dir", error.to_string()))?;
        let mut config =
            config::load().map_err(|error| CommandError::new("config-read", error.to_string()))?;
        config.apply_defaults();
        // 个人模式不需要先解锁共享密码库。凭据故障也应允许打开设置排障。
        let password = if config::personal(&config.server) && !cfg!(target_os = "macos") {
            Ok(None)
        } else {
            secrets::load_system(&config_dir)
        };
        let error = password.as_ref().err().map(|e| e.to_string());
        let controller = Self::from_config(config_dir, config, password.unwrap_or(None));
        if let Some(message) = error {
            controller.add_event("warning", message);
        }
        Ok(controller)
    }

    fn from_config(
        config_dir: std::path::PathBuf,
        config: AppConfig,
        password: Option<String>,
    ) -> Self {
        let password_set = password.is_some();
        let password_hash = password
            .as_deref()
            .map(secrets::hash_of)
            .unwrap_or_default();
        let mut state = AppState::from_config(&config, password_set);
        state.events = load_history_events(&config_dir);
        Self {
            state: Mutex::new(state),
            config: Mutex::new(config),
            password_hash: Mutex::new(password_hash),
            history_lock: Mutex::new(()),
            lifecycle_lock: Mutex::new(()),
            client: Mutex::new(None),
            audio: Mutex::new(None),
            catalog: Mutex::new(Catalog::default()),
            thread: Mutex::new(None),
            app: Mutex::new(None),
            idle_sleep_guard: Mutex::new(None),
            injector: Arc::new(KeyInjector::new()),
            inject_warned: std::sync::atomic::AtomicBool::new(false),
            config_dir,
        }
    }

    pub fn attach_app(&self, app: AppHandle) {
        if let Ok(mut slot) = self.app.lock() {
            *slot = Some(app);
        }
    }

    pub fn snapshot(&self) -> Result<AppState, CommandError> {
        self.state
            .lock()
            .map(|state| state.clone())
            .map_err(|_| CommandError::new("state-lock", "应用状态锁已损坏"))
    }

    fn refresh_fn_accessibility(&self) {
        let trusted = accessibility_trusted();
        self.update_state(|state| state.fn_accessibility_granted = trusted);
    }

    pub fn connect(self: &Arc<Self>) -> Result<(), CommandError> {
        let _lifecycle_guard = self
            .lifecycle_lock
            .lock()
            .map_err(|_| CommandError::new("lifecycle-lock", "连接生命周期锁已损坏"))?;
        if self.snapshot()?.personal {
            self.persist_permission(true)?;
        }
        self.connect_inner()
    }

    fn persist_permission(&self, allowed: bool) -> Result<(), CommandError> {
        let mut config = self
            .config
            .lock()
            .map_err(|_| CommandError::new("config-lock", "配置状态锁已损坏"))?;
        let mut next = config.clone();
        next.remote_allowed = allowed;
        config::save_to(&self.config_dir.join("config.json"), &next)
            .map_err(|e| CommandError::new("config-write", e.to_string()))?;
        *config = next;
        drop(config);
        self.update_state(|s| s.remote_allowed = allowed);
        Ok(())
    }

    fn connect_inner(self: &Arc<Self>) -> Result<(), CommandError> {
        self.stop_client();
        // 重连前强制释放 Fn：旧连接的 PeerOffline 事件可能因 fatal 而未送达
        self.injector.release();
        let (config, state) = {
            let config = self
                .config
                .lock()
                .map_err(|_| CommandError::new("config-lock", "配置状态锁已损坏"))?
                .clone();
            let state = self
                .state
                .lock()
                .map_err(|_| CommandError::new("state-lock", "应用状态锁已损坏"))?
                .clone();
            (config, state)
        };
        config::parse_server(&config.server)
            .map_err(|error| CommandError::new("invalid-server", error.to_string()))?;
        let (device_id, device_key, password_hash) = if config::personal(&config.server) {
            if !config.remote_allowed {
                return Err(CommandError::new("disabled", "请先允许远程语音"));
            }
            let pair = Pairing::load(&self.config_dir, false)
                .map_err(|e| CommandError::new("pairing", e))?;
            (pair.id(), pair.key, secrets::hash_of(&pair.secret))
        } else {
            if !cfg!(target_os = "macos") {
                let current = secrets::load_system(&self.config_dir)
                    .map_err(|e| CommandError::new("store_unavailable", e.to_string()))?;
                if config.perm_in_keychain && current.is_none() {
                    return Err(CommandError::new(
                        "store_missing",
                        "已保存的服务器密码缺失，请恢复系统凭据",
                    ));
                }
                *self
                    .password_hash
                    .lock()
                    .map_err(|_| CommandError::new("state-lock", "密码状态不可用"))? =
                    current.as_deref().map(secrets::hash_of).unwrap_or_default();
                self.update_state(|state| state.password_set = current.is_some());
            }
            let device = identity::load_or_create()
                .map_err(|error| CommandError::new("device-identity", error.to_string()))?;
            let hash = self
                .password_hash
                .lock()
                .map_err(|_| CommandError::new("state-lock", "服务器密码状态锁已损坏"))?
                .clone();
            (device.device_id, device.device_key, hash)
        };
        let tls_mode = config::tls_mode(&config.server);
        let fingerprint = match tls_mode {
            config::TlsMode::Strict | config::TlsMode::Https => String::new(),
            _ => config::trusted_fingerprint(&config, &config.server),
        };
        let registration = Registration {
            name: if state.personal && state.name.trim().is_empty() {
                format!("{} {}", platform_label(), &device_id[5..11])
            } else {
                state.name.clone()
            },
            password_hash,
        };
        let owner = Arc::downgrade(self);
        let output = DesktopSink::spawn(audio_target(&config), move || {
            if let Some(controller) = owner.upgrade() {
                controller.refresh_audio();
            }
        })
        .map_err(|error| CommandError::new("audio-thread", error.to_string()))?;
        let output = Arc::new(output);
        let sink: Arc<dyn AudioSink> = output.clone();
        *self
            .audio
            .lock()
            .map_err(|_| CommandError::new("audio-lock", "音频状态锁已损坏"))? = Some(output);
        let weak = Arc::downgrade(self);
        let events = Arc::new(move |event: RelayEvent| {
            if let Some(controller) = weak.upgrade() {
                controller.handle_relay_event(event);
            }
        });
        let tofu_controller = Arc::downgrade(self);
        let tofu_store = Arc::new(move |fingerprint: String, server_key: String| {
            let controller = tofu_controller
                .upgrade()
                .ok_or_else(|| "应用控制器已退出".to_string())?;
            controller
                .persist_fingerprint(&server_key, &fingerprint)
                .map_err(|error| error.message)
        });
        let client = RelayClient::new_with_tofu_store(RelayClientOptions {
            server: config.server.clone(),
            fingerprint,
            tls_mode,
            auto_reconnect: config.auto_reconnect,
            device_id,
            device_key,
            registration,
            sink,
            events,
            tofu_store,
        });
        // 先发布连接中状态，再启动线程，避免极快的本地连接被旧状态覆盖。
        self.update_state(|state| {
            state.status = "connecting".to_string();
            state.detail = config.server.clone();
            state.fatal_code.clear();
            state.audio_error.clear();
            state.audio = AudioState::default();
            state.peer_name.clear();
            state.talking = false;
            state.double_started = false;
            state.audio_frames = 0;
            state.audio_bytes = 0;
            state.dropped_audio_frames = 0;
        });
        self.refresh_audio();
        *self
            .client
            .lock()
            .map_err(|_| CommandError::new("client-lock", "连接状态锁已损坏"))? =
            Some(Arc::clone(&client));
        let thread = client.start();
        match self.thread.lock() {
            Ok(mut slot) => *slot = Some(thread),
            Err(_) => {
                client.stop();
                let _ = thread.join();
                let _ = self.client.lock().map(|mut slot| slot.take());
                return Err(CommandError::new("thread-lock", "网络线程状态锁已损坏"));
            }
        }
        Ok(())
    }

    pub fn disconnect(&self) -> Result<(), CommandError> {
        let _lifecycle_guard = self
            .lifecycle_lock
            .lock()
            .map_err(|_| CommandError::new("lifecycle-lock", "连接生命周期锁已损坏"))?;
        self.stop_inner();
        if self.snapshot()?.personal {
            self.persist_permission(false)?;
        }
        Ok(())
    }

    fn stop_inner(&self) {
        self.stop_client();
        self.injector.release();
        self.update_state(|state| {
            state.status = "stopped".to_string();
            state.detail.clear();
            state.fatal_code.clear();
            state.talking = false;
            state.double_started = false;
            state.peer_name.clear();
            state.fatal_code.clear();
        });
    }

    fn stop_client(&self) {
        let audio = self.audio.lock().ok().and_then(|mut slot| slot.take());
        if let Some(output) = &audio {
            output.close();
        }
        if let Ok(mut client) = self.client.lock() {
            if let Some(client) = client.take() {
                client.stop();
            }
        }
        if let Ok(mut thread) = self.thread.lock() {
            if let Some(thread) = thread.take() {
                let _ = thread.join();
            }
        }
        if let Some((status, error, stats)) = audio.as_ref().and_then(|a| a.snapshot()) {
            self.update_state(|s| apply_output(s, status, error, stats));
        }
        // 不在音频入口锁或快照锁内等待工作线程退出。
        drop(audio);
    }

    fn shutdown(&self) {
        // 先解绑界面，再等待连接结束。最后兜底释放可能仍处于按下状态的 Fn。
        if let Ok(mut app) = self.app.lock() {
            *app = None;
        }
        let _lifecycle_guard = self.lifecycle_lock.lock().ok();
        self.stop_client();
        self.injector.release();
        self.release_idle_sleep_guard();
        #[cfg(target_os = "linux")]
        audio::linux::disable();
    }

    /// 按连接状态同步空闲睡眠断言：连接活跃时获取，停止/致命错误时释放。
    fn sync_idle_sleep_guard(&self) {
        let Ok(mut guard) = self.idle_sleep_guard.lock() else {
            return;
        };
        // 取得电源锁后再读取当前状态，过期通知不能重新申请已释放的断言。
        let Ok(want) = self
            .state
            .lock()
            .map(|state| status_keeps_awake(&state.status))
        else {
            return;
        };
        if want && guard.is_none() {
            match IdleSleepGuard::acquire() {
                Ok(acquired) => *guard = Some(acquired),
                Err(error) => eprintln!("阻止系统空闲休眠失败：{error}"),
            }
        } else if !want {
            *guard = None;
        }
        let power = if !want {
            "idle"
        } else if guard.is_some() {
            "active"
        } else {
            "unavailable"
        };
        self.update_state(|state| {
            if status_keeps_awake(&state.status) == want {
                state.capabilities.keep_awake = power;
            }
        });
    }

    fn release_idle_sleep_guard(&self) {
        if let Ok(mut guard) = self.idle_sleep_guard.lock() {
            *guard = None;
        }
    }

    #[allow(clippy::too_many_arguments)] // Tauri command 参数须扁平供前端按名调用
    pub fn save_settings(
        self: &Arc<Self>,
        server: String,
        name: String,
        audio_device: String,
        dictation_enabled: bool,
        dictation_mode: String,
        auto_reconnect: bool,
        audio_selection: Option<Selection>,
    ) -> Result<AppState, CommandError> {
        config::parse_server(&server)
            .map_err(|error| CommandError::new("invalid-server", error.to_string()))?;
        if name.chars().count() > 128 {
            return Err(CommandError::new(
                "invalid-name",
                "设备名不能超过 128 个字符",
            ));
        }
        if audio_selection.is_none()
            && ((cfg!(target_os = "macos") && audio_device.trim().is_empty())
                || audio_device.chars().count() > 128)
        {
            return Err(CommandError::new("invalid-audio-device", "音频设备名无效"));
        }
        if dictation_mode != "hold" && dictation_mode != "double" {
            return Err(CommandError::new(
                "invalid-dictation-mode",
                "语音输入模拟方式无效",
            ));
        }
        let _lifecycle_guard = self
            .lifecycle_lock
            .lock()
            .map_err(|_| CommandError::new("lifecycle-lock", "连接生命周期锁已损坏"))?;
        let current_state = self.snapshot()?;
        let active = matches!(
            current_state.status.as_str(),
            "connecting" | "registered" | "bridged" | "reconnecting"
        );
        let audio_only = audio_selection.as_ref().is_some_and(|s| s.audio_only);
        let (server, name, auto_reconnect) = if audio_only {
            (
                current_state.server.clone(),
                current_state.name.clone(),
                current_state.auto_reconnect,
            )
        } else {
            (
                server.trim().to_owned(),
                name.trim().to_owned(),
                auto_reconnect,
            )
        };
        let connection_changed = server != current_state.server
            || name != current_state.name
            || auto_reconnect != current_state.auto_reconnect;
        let selection = if let Some(selection) = audio_selection {
            let devices = probe_routes()?;
            let talking = self.snapshot()?.talking;
            let catalog = self
                .catalog
                .lock()
                .map_err(|_| CommandError::new("catalog-lock", "设备目录不可用"))?;
            let route = catalog
                .resolve(&selection, &devices, talking)
                .map_err(|code| {
                    CommandError::new(
                        code,
                        if code == "catalog_changed" {
                            "设备列表已变化，请重新选择"
                        } else {
                            "更换设备需确认，当前声音可能转到新设备"
                        },
                    )
                })?;
            Some(route)
        } else {
            None
        };
        let audio_device = selection
            .as_ref()
            .map(|r| r.display_name.clone())
            .unwrap_or_else(|| audio_device.trim().to_owned());
        let (dictation_enabled, dictation_mode) =
            if audio_only || current_state.capabilities.dictation_modes.is_empty() {
                (
                    current_state.dictation_enabled,
                    current_state.dictation_mode.clone(),
                )
            } else {
                (dictation_enabled, dictation_mode)
            };
        let dictation_changed = dictation_enabled != current_state.dictation_enabled
            || dictation_mode != current_state.dictation_mode;
        #[cfg(target_os = "linux")]
        let creating = selection.as_ref().is_some_and(|r| r.kind == "managed");
        #[cfg(target_os = "linux")]
        if creating {
            audio::linux::enable(&self.config_dir)
                .map_err(|e| CommandError::new("module_failed", e.to_string()))?;
        }
        let change = {
            let mut config = self
                .config
                .lock()
                .map_err(|_| CommandError::new("config-lock", "配置状态锁已损坏"))?;
            let mut next = config.clone();
            if config::personal(&server) != config::personal(&config.server) {
                next.remote_allowed = false;
            }
            next.server = server.clone();
            next.name = name.clone();
            if let Some(route) = selection {
                next.audio_route = Some(
                    serde_json::to_value(route)
                        .map_err(|e| CommandError::new("invalid-route", e.to_string()))?,
                );
            } else if config.audio_device != audio_device && config.audio_route.is_some() {
                return Err(CommandError::new(
                    "catalog_changed",
                    "请从设备目录选择新路由",
                ));
            }
            next.audio_device = audio_device.clone();
            let change =
                (audio_target(&next) != audio_target(&config)).then(|| audio_target(&next));
            next.auto_reconnect = auto_reconnect;
            next.dictation_enabled = dictation_enabled;
            next.dictation_mode = dictation_mode.clone();
            if let Err(error) = config::save_to(&self.config_dir.join("config.json"), &next) {
                #[cfg(target_os = "linux")]
                if creating && !managed(&config) {
                    audio::linux::disable();
                }
                return Err(CommandError::new("config-write", error.to_string()));
            }
            *config = next;
            change
        };
        if let Some(target) = change.as_ref().filter(|_| active && !connection_changed) {
            if let Some(output) = self.current_output() {
                output.switch(target.clone());
            }
        }
        self.update_state(|state| {
            if state.personal != config::personal(&server) {
                state.remote_allowed = false;
            }
            state.personal = config::personal(&server);
            state.server = server.clone();
            state.name = name.clone();
            state.audio_device = audio_device.clone();
            state.auto_reconnect = auto_reconnect;
            state.dictation_enabled = dictation_enabled;
            state.dictation_mode = dictation_mode.clone();
            // 配置和 TALK 在同一状态锁内生效，旧模式的回调不能在释放后再按下 Fn。
            if change.is_some() || dictation_changed || connection_changed {
                state.double_started = false;
                self.injector.release();
            }
        });
        self.inject_warned
            .store(false, std::sync::atomic::Ordering::Relaxed);
        if current_state.personal != config::personal(&server) {
            self.stop_inner();
        } else if active && connection_changed {
            self.connect_inner()?;
        } else if change.is_some() {
            self.refresh_audio();
        }
        self.snapshot()
    }

    /// 设置服务器密码（协议 v4）：原文进 Keychain，REGISTER 把哈希推送给服务器。
    pub fn set_server_password(
        self: &Arc<Self>,
        password: String,
    ) -> Result<AppState, CommandError> {
        let _lifecycle_guard = self
            .lifecycle_lock
            .lock()
            .map_err(|_| CommandError::new("lifecycle-lock", "连接生命周期锁已损坏"))?;
        let password = password.trim().to_string();
        let in_keychain = secrets::save_permanent(&self.config_dir, &SystemKeychain, &password)
            .map_err(|error| CommandError::new("password-write", error.to_string()))?;
        {
            let mut config = self
                .config
                .lock()
                .map_err(|_| CommandError::new("config-lock", "配置状态锁已损坏"))?;
            config.perm_in_keychain = in_keychain;
            config::save(&config)
                .map_err(|error| CommandError::new("config-write", error.to_string()))?;
        }
        {
            let mut hash = self
                .password_hash
                .lock()
                .map_err(|_| CommandError::new("state-lock", "服务器密码状态锁已损坏"))?;
            *hash = secrets::hash_of(&password);
        }
        self.update_state(|state| state.password_set = true);
        self.update_registration();
        self.add_event("info", "服务器密码已更新，手机端输入该密码即可控制本机");
        self.snapshot()
    }

    /// 停用服务器密码（清空后 Mac 只注册设备名，手机端无法再认证）。
    pub fn clear_server_password(&self) -> Result<AppState, CommandError> {
        let _lifecycle_guard = self
            .lifecycle_lock
            .lock()
            .map_err(|_| CommandError::new("lifecycle-lock", "连接生命周期锁已损坏"))?;
        secrets::clear_permanent(&self.config_dir, &SystemKeychain)
            .map_err(|error| CommandError::new("password-delete", error.to_string()))?;
        {
            let mut config = self
                .config
                .lock()
                .map_err(|_| CommandError::new("config-lock", "配置状态锁已损坏"))?;
            config.perm_in_keychain = false;
            config::save(&config)
                .map_err(|error| CommandError::new("config-write", error.to_string()))?;
        }
        {
            let mut hash = self
                .password_hash
                .lock()
                .map_err(|_| CommandError::new("state-lock", "服务器密码状态锁已损坏"))?;
            hash.clear();
        }
        self.update_state(|state| state.password_set = false);
        self.update_registration();
        self.add_event("warning", "服务器密码已停用，手机端将无法连接");
        self.snapshot()
    }

    /// 手机扫码配对载荷包含中继地址、密码和本机持久设备 ID。
    /// 需要密码原文，只在用户显式出示二维码时从 Keychain 读取。
    pub fn get_pairing_payload(&self) -> Result<String, CommandError> {
        let _guard = self
            .lifecycle_lock
            .lock()
            .map_err(|_| CommandError::new("lifecycle-lock", "连接生命周期锁已损坏"))?;
        let state = self.snapshot()?;
        if state.personal {
            if !state.remote_allowed {
                return Err(CommandError::new("disabled", "请先允许远程语音"));
            }
            let pair = Pairing::load(&self.config_dir, false)
                .map_err(|e| CommandError::new("pairing", e))?;
            let authority = config::server_key(&state.server)
                .map_err(|e| CommandError::new("invalid-server", e.to_string()))?;
            return Ok(format!(
                "rvp://{authority}?s={}&d={}&n={}",
                pair.secret,
                pair.id(),
                urlencode(&state.name)
            ));
        }
        let password = secrets::load_system(&self.config_dir)
            .map_err(|e| CommandError::new("store_unavailable", e.to_string()))?
            .ok_or_else(|| {
                CommandError::new("password-missing", "请先在连接设置里设置服务器密码")
            })?;
        let authority = config::server_key(&state.server)
            .map_err(|error| CommandError::new("invalid-server", error.to_string()))?;
        let device = identity::load_or_create()
            .map_err(|error| CommandError::new("device-identity", error.to_string()))?;
        // HTTPS 配对码使用专用 URI，避免系统相机将密码作为浏览器 URL 发出。
        let scheme = match config::tls_mode(&state.server) {
            config::TlsMode::Https => "rvh://",
            config::TlsMode::Strict => "rvs://",
            config::TlsMode::Tofu => "rv://",
            config::TlsMode::Auto => "",
        };
        let mut payload = format!(
            "{scheme}{authority}?s={}&d={}",
            urlencode(&password),
            urlencode(&device.device_id),
        );
        if !state.name.trim().is_empty() {
            payload.push_str("&n=");
            payload.push_str(&urlencode(state.name.trim()));
        }
        Ok(payload)
    }

    fn current_output(&self) -> Option<Arc<DesktopSink>> {
        self.audio.lock().ok().and_then(|s| s.clone())
    }

    fn refresh_audio(&self) {
        // 通知本身不带旧流的数据。进入状态锁后只从当前连接读取最新快照。
        self.update_state(|state| {
            if let Some((status, error, stats)) = self.current_output().and_then(|a| a.snapshot()) {
                if !error.is_empty() && state.audio_error != error {
                    state.double_started = false;
                    self.injector.release();
                }
                apply_output(state, status, error, stats);
            }
        });
    }

    fn list_audio_routes(&self) -> Result<Catalog, CommandError> {
        let _guard = self
            .lifecycle_lock
            .lock()
            .map_err(|_| CommandError::new("lifecycle-lock", "连接状态不可用"))?;
        let devices = probe_routes()?;
        let target = self
            .config
            .lock()
            .map(|cfg| audio_target(&cfg))
            .map_err(|_| CommandError::new("config-lock", "设置不可用"))?;
        let mut catalog = self
            .catalog
            .lock()
            .map_err(|_| CommandError::new("catalog-lock", "目录不可用"))?;
        catalog.refresh(devices, &target);
        Ok(catalog.clone())
    }

    pub fn list_audio_devices(&self) -> Result<Vec<String>, CommandError> {
        audio::list_output_devices()
            .map_err(|error| CommandError::new("audio-enumeration", error.to_string()))
    }

    pub fn clear_history(&self) -> Result<AppState, CommandError> {
        let _history_guard = self
            .history_lock
            .lock()
            .map_err(|_| CommandError::new("history-lock", "历史记录锁已损坏"))?;
        history::clear(&self.config_dir)
            .map_err(|error| CommandError::new("history-delete", error.to_string()))?;
        self.update_state(|state| state.events.clear());
        self.snapshot()
    }

    /// 清除当前服务器的 TOFU 记录；证书更换后需用户明确确认并重新连接。
    pub fn clear_server_trust(self: &Arc<Self>) -> Result<AppState, CommandError> {
        let _lifecycle_guard = self
            .lifecycle_lock
            .lock()
            .map_err(|_| CommandError::new("lifecycle-lock", "连接生命周期锁已损坏"))?;
        let current = self.snapshot()?;
        config::parse_server(&current.server)
            .map_err(|error| CommandError::new("invalid-server", error.to_string()))?;
        {
            let mut config = self
                .config
                .lock()
                .map_err(|_| CommandError::new("config-lock", "配置状态锁已损坏"))?;
            let mut next = config.clone();
            config::clear_fingerprint(&mut next, &current.server)
                .map_err(|error| CommandError::new("tofu-clear", error.to_string()))?;
            config::save(&next)
                .map_err(|error| CommandError::new("tofu-clear", error.to_string()))?;
            *config = next;
        }
        let active = matches!(
            current.status.as_str(),
            "connecting" | "registered" | "bridged" | "reconnecting"
        );
        self.add_event("warning", "已清除当前服务器信任，下次连接将重新建立");
        if active {
            self.connect_inner()?;
        }
        self.snapshot()
    }

    /// 手动放下 Fn（界面按钮 / 物理 Fn 抬起之外的确定性兜底）。
    /// 解除后保持释放，直到手机新一轮按下（TALK true）才恢复模拟。
    pub fn manual_release(&self) -> Result<(), CommandError> {
        let mut held = false;
        self.update_state(|_| {
            self.injector.release();
            held = self.injector.is_held();
        });
        if held {
            return Err(CommandError::new("release-fn", "未能放下 Fn，请重试"));
        }
        self.add_event("info", "已手动放下 Fn，手机再次按下说话时会自动恢复");
        Ok(())
    }

    fn persist_fingerprint(&self, server: &str, fingerprint: &str) -> Result<(), CommandError> {
        let mut config = self
            .config
            .lock()
            .map_err(|_| CommandError::new("config-lock", "配置状态锁已损坏"))?;
        let mut next = config.clone();
        config::remember_fingerprint(&mut next, server, fingerprint)
            .map_err(|error| CommandError::new("tofu-store", error.to_string()))?;
        config::save(&next).map_err(|error| CommandError::new("tofu-store", error.to_string()))?;
        *config = next;
        Ok(())
    }

    fn update_registration(&self) {
        if self.snapshot().map(|s| s.personal).unwrap_or(true) {
            return;
        }
        let (client, state, password_hash) = match (
            self.client.lock().ok().and_then(|client| client.clone()),
            self.state.lock().ok().map(|state| state.clone()),
            self.password_hash.lock().ok().map(|hash| hash.clone()),
        ) {
            (Some(client), Some(state), Some(password_hash)) => (client, state, password_hash),
            _ => return,
        };
        client.update_registration(Registration {
            name: state.name,
            password_hash,
        });
    }

    fn handle_relay_event(&self, event: RelayEvent) {
        match event {
            RelayEvent::Connecting { server } => self.update_state(|state| {
                state.status = "connecting".to_string();
                state.detail = server;
            }),
            RelayEvent::Reconnecting { detail } => {
                // 与中继失联即释放 Fn：断线期间收不到手机的"松开"帧，
                // 主动释放防止 Fn 悬空（重桥后手机会重发当前状态恢复语义）
                self.injector.release();
                self.update_state(|state| {
                    state.status = "reconnecting".to_string();
                    state.detail = detail;
                    state.peer_name.clear();
                    state.talking = false;
                    state.double_started = false;
                })
            }
            RelayEvent::TofuEstablished => self.add_event("info", "已建立服务器信任"),
            RelayEvent::Registered => self.update_state(|state| {
                state.status = "registered".to_string();
                state.detail = "等待手机连接".to_string();
            }),
            RelayEvent::PeerName { name } => self.update_state(|state| state.peer_name = name),
            RelayEvent::PeerOnline => self.update_state(|state| {
                state.status = "bridged".to_string();
                state.detail = if state.peer_name.is_empty() {
                    "手机已连接".to_string()
                } else {
                    format!("{} 已连接", state.peer_name)
                };
            }),
            RelayEvent::PeerOffline => {
                // 对端掉线必须强制释放 Fn，防止手机崩溃/断网后 Fn 悬空（设计 §1）
                self.injector.release();
                self.update_state(|state| {
                    state.status = "registered".to_string();
                    state.detail = "等待手机连接".to_string();
                    state.peer_name.clear();
                    state.talking = false;
                    state.double_started = false;
                })
            }
            RelayEvent::PeerTalking { on } => {
                let mut injection_error = None;
                self.update_state(|state| {
                    if let Some(mode) = state.update_talking(on) {
                        if on {
                            let ready = self
                                .current_output()
                                .and_then(|a| a.snapshot())
                                .is_some_and(|(audio, _, _)| audio.state == "ready");
                            if !ready {
                                return;
                            }
                        } else if mode == InjectMode::Double
                            && !std::mem::take(&mut state.double_started)
                        {
                            return;
                        }
                        injection_error = self.injector.set_talking(on, mode).err();
                        if on && mode == InjectMode::Double {
                            state.double_started = injection_error.is_none();
                        }
                    }
                });
                if let Some(message) = injection_error {
                    self.refresh_fn_accessibility();
                    // 权限类错误每次 PTT 都会触发，只提示一次避免刷屏
                    if !self
                        .inject_warned
                        .swap(true, std::sync::atomic::Ordering::Relaxed)
                    {
                        self.add_event("warning", message);
                    }
                }
            }
            RelayEvent::AuthAccepted { ip } => {
                self.add_history(HistoryEntry {
                    ts: unix_now() as f64,
                    device: self.snapshot().map(|state| state.name).unwrap_or_default(),
                    kind: "手机连接".to_string(),
                    ip: ip.clone(),
                    dur_s: 0.0,
                    bytes: 0,
                    result: "✓ 已桥接".to_string(),
                });
                self.add_event("success", format!("手机已连接 · {}", ip));
            }
            RelayEvent::AuthFailed { ip, reason } => {
                self.add_history(HistoryEntry {
                    ts: unix_now() as f64,
                    device: self.snapshot().map(|state| state.name).unwrap_or_default(),
                    kind: "未知".to_string(),
                    ip: ip.clone(),
                    dur_s: 0.0,
                    bytes: 0,
                    result: "✗ 拒绝".to_string(),
                });
                self.add_event("warning", format!("连接被拒绝 · {} · {}", reason, ip));
            }
            RelayEvent::AudioStats { stats } => self.apply_audio_stats(stats),
            RelayEvent::AudioError { message } => {
                self.update_state(|state| state.audio_error = message.clone())
            }
            RelayEvent::AudioReady => self.update_state(|state| state.audio_error.clear()),
            RelayEvent::Fatal { code, message } => {
                self.update_state(|state| {
                    self.injector.release();
                    state.status = "fatal".to_string();
                    state.detail = message.clone();
                    state.fatal_code = code.clone();
                    state.peer_name.clear();
                    state.talking = false;
                    state.double_started = false;
                });
                // 证书更换是可恢复操作而非故障：不进错误事件流，前端有专用恢复入口
                if code != "cert-changed" {
                    self.add_event("error", format!("{}: {}", code, message));
                }
            }
            RelayEvent::Stopped => {
                self.injector.release();
                self.update_state(|state| {
                    if state.status != "fatal" {
                        state.status = "stopped".to_string();
                        state.detail.clear();
                        state.talking = false;
                        state.double_started = false;
                    }
                })
            }
        }
    }

    fn apply_audio_stats(&self, stats: SinkStats) {
        self.update_state(|state| {
            state.audio_frames = stats.frames;
            state.audio_bytes = stats.bytes;
            state.dropped_audio_frames = stats.dropped_frames;
        });
    }

    fn add_history(&self, entry: HistoryEntry) {
        let failed = self
            .history_lock
            .lock()
            .map(|_history_guard| history::append(&self.config_dir, entry).is_err())
            .unwrap_or(true);
        if failed {
            self.add_event("warning", "历史记录保存失败");
        }
    }

    fn add_event(&self, level: impl Into<String>, message: impl Into<String>) {
        self.update_state(|state| {
            state.events.insert(
                0,
                UiEvent {
                    at: unix_now(),
                    level: level.into(),
                    message: message.into(),
                },
            );
            state.events.truncate(MAX_EVENTS);
        });
    }

    /// 状态真正变化才推送给前端：音频输出失败时同一错误可能按帧重复上报
    /// （约 50 次/秒），值未变就不应触发全量 UI 重绘
    fn update_state<F>(&self, update: F)
    where
        F: FnOnce(&mut AppState),
    {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        let before = state.clone();
        update(&mut state);
        state.fn_held = self.injector.is_held();
        if *state == before {
            return;
        }
        state.revision = before.revision.saturating_add(1);
        let status_changed = state.status != before.status;
        let snapshot = state.clone();
        drop(state);
        let app = self.app.lock().ok().and_then(|app| app.clone());
        if let Some(app) = app {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            if tray::status_text(&before) != tray::status_text(&snapshot) {
                tray::refresh_status(&app);
            }
            let _ = app.emit("app-state", snapshot);
        }
        if status_changed {
            self.sync_idle_sleep_guard();
        }
    }
}

#[cfg(target_os = "linux")]
fn managed(cfg: &AppConfig) -> bool {
    audio_target(cfg)
        .saved()
        .ok()
        .flatten()
        .is_some_and(|r| r.kind == "managed")
}

fn audio_target(config: &AppConfig) -> Target {
    Target {
        legacy: config.audio_device.clone(),
        route: config.audio_route.clone(),
    }
}

fn probe_routes() -> Result<Vec<routes::Route>, CommandError> {
    routes::probe().map_err(|e| CommandError::new("audio-enumeration", e.to_string()))
}

fn apply_output(state: &mut AppState, status: AudioState, error: String, stats: SinkStats) {
    state.audio = status;
    state.audio_error = error;
    state.audio_frames = stats.frames;
    state.audio_bytes = stats.bytes;
    state.dropped_audio_frames = stats.dropped_frames;
}

impl Drop for AppController {
    fn drop(&mut self) {
        self.injector.release();
        self.stop_client();
        self.release_idle_sleep_guard();
    }
}

/// 配对载荷的 query 值编码（与前端 encodeURIComponent 等价的子集：组件编码）。
fn urlencode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn load_history_events(config_dir: &std::path::Path) -> Vec<UiEvent> {
    let Ok(entries) = history::load(config_dir) else {
        return Vec::new();
    };
    entries
        .into_iter()
        .take(MAX_EVENTS)
        .map(|entry| {
            let level = if entry.result.starts_with('✓') {
                "success"
            } else if entry.result.starts_with('✗') {
                "warning"
            } else {
                "info"
            };
            let message = [
                (!entry.device.is_empty()).then_some(entry.device),
                (!entry.kind.is_empty()).then_some(entry.kind),
                (!entry.ip.is_empty()).then_some(entry.ip),
                (!entry.result.is_empty()).then_some(entry.result),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
            UiEvent {
                at: entry.ts as i64,
                level: level.to_string(),
                message,
            }
        })
        .collect()
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[tauri::command]
pub fn get_state(state: State<'_, Arc<AppController>>) -> Result<AppState, CommandError> {
    state.snapshot()
}

#[tauri::command]
pub fn connect(state: State<'_, Arc<AppController>>) -> Result<AppState, CommandError> {
    state.connect()?;
    state.snapshot()
}

#[tauri::command]
pub fn reset_pairing(state: State<'_, Arc<AppController>>) -> Result<AppState, CommandError> {
    let _guard = state
        .lifecycle_lock
        .lock()
        .map_err(|_| CommandError::new("lifecycle-lock", "连接生命周期锁已损坏"))?;
    if !state.snapshot()?.personal {
        return Err(CommandError::new("pairing", "仅适用于个人配对"));
    }
    state.stop_inner();
    state.persist_permission(false)?;
    Pairing::load(&state.config_dir, true).map_err(|e| CommandError::new("pairing", e))?;
    state.snapshot()
}

#[tauri::command]
pub fn disconnect(state: State<'_, Arc<AppController>>) -> Result<AppState, CommandError> {
    state.disconnect()?;
    state.snapshot()
}

#[tauri::command]
#[allow(clippy::too_many_arguments)] // 与 controller.save_settings 同参，扁平传递
pub fn save_settings(
    state: State<'_, Arc<AppController>>,
    server: String,
    name: String,
    audio_device: String,
    dictation_enabled: bool,
    dictation_mode: String,
    auto_reconnect: bool,
    audio_selection: Option<Selection>,
) -> Result<AppState, CommandError> {
    // 旧命令可读取和保存既有名称，新选择必须来自后端目录。
    if audio_selection.is_none() && audio_device.trim() != state.snapshot()?.audio_device {
        return Err(CommandError::new("catalog_changed", "请刷新后选择音频设备"));
    }
    state.save_settings(
        server,
        name,
        audio_device,
        dictation_enabled,
        dictation_mode,
        auto_reconnect,
        audio_selection,
    )
}

#[tauri::command]
pub fn set_server_password(
    state: State<'_, Arc<AppController>>,
    password: String,
) -> Result<AppState, CommandError> {
    state.set_server_password(password)
}

#[tauri::command]
pub fn clear_server_password(
    state: State<'_, Arc<AppController>>,
) -> Result<AppState, CommandError> {
    state.clear_server_password()
}

#[tauri::command]
pub fn get_pairing_payload(state: State<'_, Arc<AppController>>) -> Result<String, CommandError> {
    state.get_pairing_payload()
}

#[tauri::command]
pub fn list_audio_routes(state: State<'_, Arc<AppController>>) -> Result<Catalog, CommandError> {
    state.list_audio_routes()
}

/// 只撤销本机虚拟设备授权，保持手机配对和连接开关。
#[tauri::command]
pub fn disable_microphone(state: State<'_, Arc<AppController>>) -> Result<AppState, CommandError> {
    #[cfg(not(target_os = "linux"))]
    {
        let _ = state;
        Err(CommandError::new("unsupported", "当前平台没有自管麦克风"))
    }
    #[cfg(target_os = "linux")]
    {
        let _guard = state
            .lifecycle_lock
            .lock()
            .map_err(|_| CommandError::new("lifecycle-lock", "连接状态不可用"))?;
        let target = {
            let mut config = state
                .config
                .lock()
                .map_err(|_| CommandError::new("config-lock", "配置不可用"))?;
            if !managed(&config) {
                return state.snapshot();
            }
            let mut next = config.clone();
            next.audio_route = Some(serde_json::json!({"kind":"unconfigured","version":1}));
            next.audio_device.clear();
            config::save_to(&state.config_dir.join("config.json"), &next)
                .map_err(|e| CommandError::new("config-write", e.to_string()))?;
            *config = next;
            audio_target(&config)
        };
        if let Some(output) = state.current_output() {
            output.switch(target);
        }
        audio::linux::disable();
        state.update_state(|s| {
            state.injector.release();
            s.double_started = false;
            s.audio_device.clear();
            s.audio = AudioState::default();
            s.audio_error.clear();
        });
        state.refresh_audio();
        state.snapshot()
    }
}

#[tauri::command]
pub fn retry_audio(state: State<'_, Arc<AppController>>) -> Result<AppState, CommandError> {
    let _guard = state
        .lifecycle_lock
        .lock()
        .map_err(|_| CommandError::new("lifecycle-lock", "连接状态不可用"))?;
    #[cfg(target_os = "linux")]
    if state.config.lock().is_ok_and(|cfg| managed(&cfg)) {
        audio::linux::enable(&state.config_dir)
            .map_err(|e| CommandError::new("module_failed", e.to_string()))?;
        if state.current_output().is_none() {
            state.update_state(|s| {
                s.audio_error.clear();
                s.audio = AudioState::default();
            });
            return state.snapshot();
        }
    }
    let output = state
        .current_output()
        .ok_or_else(|| CommandError::new("audio-idle", "请先启动接收端"))?;
    output.retry();
    state.refresh_audio();
    state.snapshot()
}

#[tauri::command]
pub fn list_audio_devices(
    state: State<'_, Arc<AppController>>,
) -> Result<Vec<String>, CommandError> {
    state.list_audio_devices()
}

#[tauri::command]
pub fn release_fn(state: State<'_, Arc<AppController>>) -> Result<AppState, CommandError> {
    require_fn()?;
    state.manual_release()?;
    state.snapshot()
}

#[tauri::command]
pub fn request_fn_accessibility(
    state: State<'_, Arc<AppController>>,
) -> Result<AppState, CommandError> {
    require_fn()?;
    request_accessibility();
    state.refresh_fn_accessibility();
    state.snapshot()
}

#[tauri::command]
pub fn open_fn_accessibility(
    state: State<'_, Arc<AppController>>,
) -> Result<AppState, CommandError> {
    require_fn()?;
    #[cfg(target_os = "macos")]
    {
        use std::{ffi::OsStr, process::Command};

        // 以当前进程路径为准，Finder 可直接定位这个安装包。
        if let Ok(executable) = std::env::current_exe() {
            if let Some(bundle) = executable
                .ancestors()
                .find(|path| path.extension() == Some(OsStr::new("app")))
            {
                let _ = Command::new("/usr/bin/open").arg("-R").arg(bundle).status();
            }
        }
        let settings = Command::new("/usr/bin/open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
            .status();
        if !settings.is_ok_and(|status| status.success()) {
            return Err(CommandError::new(
                "fn-accessibility-settings",
                "无法打开系统设置，请手动在「隐私与安全性」中打开「辅助功能」",
            ));
        }
    }
    state.refresh_fn_accessibility();
    state.snapshot()
}

#[tauri::command]
pub fn clear_history(state: State<'_, Arc<AppController>>) -> Result<AppState, CommandError> {
    state.clear_history()
}

#[tauri::command]
pub fn clear_server_trust(state: State<'_, Arc<AppController>>) -> Result<AppState, CommandError> {
    state.clear_server_trust()
}

pub fn run_tauri() {
    let controller = match AppController::new() {
        Ok(controller) => Arc::new(controller),
        Err(error) => {
            eprintln!("{}: {}", error.code, error.message);
            return;
        }
    };
    let setup_controller = Arc::clone(&controller);
    let app = tauri::Builder::default()
        .manage(controller)
        .setup(move |app| {
            setup_controller.attach_app(app.handle().clone());
            #[cfg(target_os = "linux")]
            if setup_controller
                .config
                .lock()
                .is_ok_and(|cfg| managed(&cfg))
            {
                if let Err(error) = audio::linux::enable(&setup_controller.config_dir) {
                    setup_controller.update_state(|s| {
                        s.audio_error = error.to_string();
                        s.audio.state = "blocked";
                        s.audio.code = "module_failed";
                    });
                }
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            match tray::setup(app) {
                Ok(()) => {
                    setup_controller.update_state(|state| state.capabilities.tray = "available")
                }
                Err(error) => {
                    setup_controller.add_event("warning", format!("菜单栏入口创建失败 · {error}"))
                }
            }
            // 物理 Fn 抬起即可手动放下悬空的模拟 Fn；失败仅提示（界面按钮仍可用）
            if let Err(message) = install_fn_release_tap(Arc::clone(&setup_controller.injector)) {
                setup_controller.add_event("warning", message);
            }
            if setup_controller
                .snapshot()
                .map(|state| state.should_connect_on_startup())
                .unwrap_or(false)
            {
                if let Err(error) = setup_controller.connect() {
                    setup_controller.add_event("warning", error.message);
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::Focused(true) => {
                window
                    .state::<Arc<AppController>>()
                    .refresh_fn_accessibility();
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            WindowEvent::CloseRequested { api, .. } => tray::hide_on_close(window, api),
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            connect,
            disconnect,
            save_settings,
            set_server_password,
            clear_server_password,
            get_pairing_payload,
            reset_pairing,
            list_audio_devices,
            list_audio_routes,
            retry_audio,
            disable_microphone,
            clear_history,
            clear_server_trust,
            release_fn,
            request_fn_accessibility,
            open_fn_accessibility
        ])
        .build(tauri::generate_context!());
    match app {
        Ok(app) => app.run(|app, event| match event {
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { .. } => tray::show_main_window(app),
            tauri::RunEvent::Exit => app.state::<Arc<AppController>>().shutdown(),
            _ => {}
        }),
        Err(error) => eprintln!("Tauri 运行失败: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn manual_release_keeps_remote_talk_until_the_next_off() {
        // 使用临时配置，检查注入决策而不实际向桌面发送按键。
        let dir = tempdir().unwrap();
        for mode in [InjectMode::Hold, InjectMode::Double] {
            let mut config = AppConfig::default();
            config.apply_defaults();
            config.dictation_enabled = true;
            if mode == InjectMode::Double {
                config.dictation_mode = "double".into();
            }
            let controller = AppController::from_config(dir.path().to_owned(), config, None);
            controller.update_state(|state| {
                // 用模拟能力检查两种按键模式，不向桌面发送事件。
                state.capabilities.dictation_modes = &["hold", "double"];
                state.status = "bridged".into();
                assert_eq!(state.update_talking(true), Some(mode));
            });
            controller.manual_release().unwrap();
            let mut state = controller.snapshot().unwrap();
            assert!(state.talking);
            assert!(!state.fn_held);
            #[cfg(target_os = "macos")]
            assert_eq!(tray::status_text(&state), "正在说话");
            assert_eq!(state.update_talking(true), None);
            assert_eq!(state.update_talking(false), Some(mode));
            assert!(!state.talking);
            assert_eq!(state.update_talking(false), None);
            assert_eq!(state.update_talking(true), Some(mode));
        }
    }

    #[test]
    fn history_is_restored_as_recent_ui_events() {
        // 测试目的：验证客户端重启后仍能恢复最近的桥接与拒绝记录。
        let dir = tempdir().unwrap();
        let entries = vec![
            HistoryEntry {
                ts: 1_700_000_002.0,
                device: "Mac B".to_string(),
                kind: "手机连接".to_string(),
                ip: "203.0.113.2".to_string(),
                result: "✗ 拒绝".to_string(),
                ..Default::default()
            },
            HistoryEntry {
                ts: 1_700_000_001.0,
                device: "Mac B".to_string(),
                kind: "手机连接".to_string(),
                ip: "203.0.113.1".to_string(),
                result: "✓ 已桥接".to_string(),
                ..Default::default()
            },
        ];
        std::fs::write(
            history::path(dir.path()),
            serde_json::to_vec(&entries).unwrap(),
        )
        .unwrap();

        let events = load_history_events(dir.path());
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].level, "warning");
        assert!(events[0].message.contains("203.0.113.2"));
        assert_eq!(events[1].level, "success");
    }

    #[test]
    fn repeated_audio_error_keeps_state_unchanged() {
        // 测试目的：update_state 的 emit 门依赖 PartialEq——同一错误重复写入
        // 不产生状态差异（否则音频失败时约 50 次/秒全量 UI 推送），清除能识别。
        let mut config = AppConfig::default();
        config.apply_defaults();
        let mut state = AppState::from_config(&config, false);
        let idle = state.clone();
        state.audio_error = "音频输出尚未启动".to_string();
        assert_ne!(state, idle);
        let failed = state.clone();
        state.audio_error = "音频输出尚未启动".to_string();
        assert_eq!(state, failed);
        state.audio_error.clear();
        assert_ne!(state, failed);
    }

    #[test]
    fn idle_sleep_guard_follows_active_relay_status() {
        // 测试目的：连接活跃期间阻止空闲休眠，等待手机/重连保持，停止/失败/断开释放。
        let dir = tempdir().unwrap();
        let mut config = AppConfig::default();
        config.apply_defaults();
        let controller = AppController::from_config(dir.path().to_owned(), config, None);
        let holding = || {
            controller
                .idle_sleep_guard
                .lock()
                .map(|guard| guard.is_some())
                .unwrap_or(false)
        };
        assert!(!holding());
        for status in ["connecting", "registered", "bridged", "reconnecting"] {
            controller.update_state(|state| state.status = status.into());
            let power = controller.snapshot().unwrap().capabilities.keep_awake;
            assert_eq!(holding(), power == "active");
            if !holding() {
                assert_eq!(power, "unavailable");
            }
        }
        for status in ["stopped", "fatal"] {
            controller.update_state(|state| state.status = status.into());
            assert!(!holding(), "{status} 应释放空闲睡眠断言");
        }
        controller.update_state(|state| state.status = "bridged".into());
        assert_eq!(
            holding(),
            controller.snapshot().unwrap().capabilities.keep_awake == "active"
        );
        controller.release_idle_sleep_guard();
        assert!(!holding());
    }

    #[test]
    fn permission_persists_and_disabled_qr_is_blocked() {
        let dir = tempfile::tempdir().unwrap();
        let ctl = AppController::from_config(dir.path().to_owned(), AppConfig::default(), None);
        let file = dir.path().join("config.json");
        assert!(ctl.get_pairing_payload().is_err());
        ctl.persist_permission(true).unwrap();
        assert!(config::load_from(&file).unwrap().remote_allowed);
        ctl.disconnect().unwrap();
        assert!(!config::load_from(&file).unwrap().remote_allowed);
        assert!(ctl.get_pairing_payload().is_err());
    }

    #[test]
    fn pairing_payload_encodes_query_values() {
        // 测试目的：配对载荷的密码/设备名必须按组件规则编码，& 等字符不得破坏结构。
        assert_eq!(urlencode("AB-CD 12"), "AB-CD%2012");
        assert_eq!(urlencode("a&b=c"), "a%26b%3Dc");
        assert_eq!(urlencode("书房"), "%E4%B9%A6%E6%88%BF");
    }
}

#[cfg(test)]
mod baseline;
