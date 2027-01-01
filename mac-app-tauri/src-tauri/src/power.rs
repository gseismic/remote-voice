//! 中继服务运行期间阻止系统空闲休眠（允许显示器休眠）。
//!
//! macOS 通过 IOKit 电源断言 `PreventUserIdleSystemSleep` 实现：只阻止系统因空闲
//! 进入睡眠，不申请 `PreventUserIdleDisplaySleep`，屏幕仍可自动熄灭；用户主动断开、
//! 连接终止或退出应用时释放。合盖与手动选择睡眠仍由系统决定。
//! Linux 依赖 logind 的 idle 抑制锁，Windows 在同一线程申请和释放系统唤醒。

/// 中继连接生命周期中需要保持系统唤醒的状态。
/// 与 controller 中判断“连接是否活跃”的状态集合一致。
pub fn status_keeps_awake(status: &str) -> bool {
    matches!(
        status,
        "connecting" | "registered" | "bridged" | "reconnecting"
    )
}

/// 空闲系统睡眠断言守卫；Drop 时自动释放。
#[derive(Debug)]
pub struct IdleSleepGuard {
    #[cfg(target_os = "macos")]
    id: u32,
    #[cfg(target_os = "linux")]
    _inhibitor: dbus::arg::OwnedFd,
    #[cfg(target_os = "windows")]
    stop: std::sync::mpsc::Sender<()>,
    #[cfg(target_os = "windows")]
    worker: Option<std::thread::JoinHandle<()>>,
}

impl IdleSleepGuard {
    /// 获取 `PreventUserIdleSystemSleep` 断言；失败返回错误信息，由调用方降级处理。
    pub fn acquire() -> Result<Self, String> {
        #[cfg(target_os = "macos")]
        {
            ffi::acquire()
        }
        #[cfg(target_os = "linux")]
        {
            use dbus::blocking::Connection;
            let bus = Connection::new_system().map_err(|_| "无法连接系统总线")?;
            let manager = bus.with_proxy(
                "org.freedesktop.login1",
                "/org/freedesktop/login1",
                std::time::Duration::from_millis(800),
            );
            let (fd,): (dbus::arg::OwnedFd,) = manager
                .method_call(
                    "org.freedesktop.login1.Manager",
                    "Inhibit",
                    ("idle", "Remote Voice", "手机语音接收中", "block"),
                )
                .map_err(|_| "logind 未授予空闲抑制锁")?;
            Ok(Self { _inhibitor: fd })
        }
        #[cfg(target_os = "windows")]
        {
            use windows_sys::Win32::System::Power::{
                SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED,
            };
            let (stop, rx) = std::sync::mpsc::channel();
            let (result, started) = std::sync::mpsc::sync_channel(1);
            let worker = std::thread::Builder::new()
                .name("idle-guard".into())
                .spawn(move || {
                    // 该 API 按调用线程生效，接收停止信号后从同一线程撤销。
                    let acquired =
                        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) } != 0;
                    if result.send(acquired).is_ok() && acquired {
                        let _ = rx.recv();
                    }
                    if acquired {
                        unsafe {
                            SetThreadExecutionState(ES_CONTINUOUS);
                        }
                    }
                })
                .map_err(|_| "无法建立唤醒线程")?;
            if started.recv() != Ok(true) {
                let _ = worker.join();
                return Err("系统拒绝阻止空闲休眠".into());
            }
            Ok(Self {
                stop,
                worker: Some(worker),
            })
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        Err("当前平台不支持阻止休眠".into())
    }
}

#[cfg(target_os = "windows")]
impl Drop for IdleSleepGuard {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(target_os = "macos")]
impl Drop for IdleSleepGuard {
    fn drop(&mut self) {
        ffi::release(self.id);
    }
}

#[cfg(target_os = "macos")]
mod ffi {
    use super::IdleSleepGuard;
    use core_foundation::base::TCFType;
    use core_foundation::string::{CFString, CFStringRef};

    type IOReturn = i32;
    type IOPMAssertionID = u32;

    const K_IORETURN_SUCCESS: IOReturn = 0;
    /// kIOPMAssertionLevelOn
    const K_IOPM_ASSERTION_LEVEL_ON: u32 = 255;
    /// 阻止系统因空闲进入睡眠；不阻止显示器休眠。
    const ASSERTION_TYPE: &str = "PreventUserIdleSystemSleep";
    const ASSERTION_NAME: &str = "Remote Voice relay active";

    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IOPMAssertionCreateWithName(
            assertion_type: CFStringRef,
            assertion_level: u32,
            assertion_name: CFStringRef,
            assertion_id: *mut IOPMAssertionID,
        ) -> IOReturn;
        fn IOPMAssertionRelease(assertion_id: IOPMAssertionID) -> IOReturn;
    }

    pub(super) fn acquire() -> Result<IdleSleepGuard, String> {
        let assertion_type = CFString::new(ASSERTION_TYPE);
        let assertion_name = CFString::new(ASSERTION_NAME);
        let mut id: IOPMAssertionID = 0;
        let result = unsafe {
            IOPMAssertionCreateWithName(
                assertion_type.as_concrete_TypeRef(),
                K_IOPM_ASSERTION_LEVEL_ON,
                assertion_name.as_concrete_TypeRef(),
                &mut id,
            )
        };
        if result == K_IORETURN_SUCCESS {
            Ok(IdleSleepGuard { id })
        } else {
            Err(format!(
                "IOPMAssertionCreateWithName 失败（IOReturn={result}）"
            ))
        }
    }

    pub(super) fn release(id: IOPMAssertionID) {
        let _ = unsafe { IOPMAssertionRelease(id) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_relay_states_keep_system_awake() {
        for status in ["connecting", "registered", "bridged", "reconnecting"] {
            assert!(status_keeps_awake(status), "{status} 应阻止空闲休眠");
        }
        for status in ["stopped", "fatal", "idle", ""] {
            assert!(!status_keeps_awake(status), "{status} 不应阻止空闲休眠");
        }
    }

    #[test]
    fn assertion_can_be_acquired_and_released() {
        // 真实调用 IOKit 断言，验证当前运行环境可以创建并在 Drop 时释放。
        let result = IdleSleepGuard::acquire();
        if cfg!(target_os = "linux") && result.is_err() {
            // 无系统总线的容器需要明确报告不可用。
            assert!(!result.unwrap_err().is_empty());
            return;
        }
        drop(result.expect("应能创建空闲睡眠断言"));
    }
}
