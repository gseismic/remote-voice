use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use thiserror::Error;

pub const PERSONAL_SERVER: &str = "https://voice-lz.github.ren";

pub fn personal(server: &str) -> bool {
    tls_mode(server) == TlsMode::Https
        && server_key(server).ok().as_deref() == Some("voice-lz.github.ren:443")
}

pub const DEFAULT_PORT: u16 = 9432;
pub const DEFAULT_AUDIO_DEVICE: &str = if cfg!(target_os = "macos") {
    "BlackHole"
} else {
    ""
};
pub const DEFAULT_DICTATION_MODE: &str = "hold";

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("配置文件读写失败: {0}")]
    Io(#[from] std::io::Error),
    #[error("配置文件格式错误: {0}")]
    Json(#[from] serde_json::Error),
    #[error("无法确定用户配置目录")]
    HomeMissing,
    #[error("检测到旧版配置目录，请先确认迁移，未创建新身份")]
    LegacyDirectory,
    #[error("服务器地址无效: {0}")]
    InvalidServer(String),
    #[error("服务器证书指纹无效")]
    InvalidFingerprint,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub server: String,
    pub remote_allowed: bool,
    pub name: String,
    pub audio_device: String,
    /// 保留未知版本的原始对象。缺失表示仍按老版本的明确设备名恢复。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_route: Option<serde_json::Value>,
    /// 断线自动重连（默认开；关闭后网络断开即停止，等用户手动连接）
    pub auto_reconnect: bool,
    /// 本机信任过的服务器证书指纹（按 server key 隔离；仅 Tofu/Auto 回落路径使用）
    pub fingerprints: BTreeMap<String, String>,
    /// 服务器密码是否已存入 Keychain（false=回退文件）
    pub perm_in_keychain: bool,
    /// 手机 PTT 是否联动模拟 Fn（macOS 语音输入）；关闭后仅音频转发
    pub dictation_enabled: bool,
    /// 模拟方式：hold=按住 Fn / double=双击 Fn（见 keyinject 模块）
    pub dictation_mode: String,
    /// 只用于迁移 PLAN-008 的单值指纹；保存时不再写回旧字段。
    #[serde(rename = "fingerprint", skip_serializing)]
    pub legacy_fingerprint: String,
    /// 只用于读取旧配置；新客户端永远不使用全局 regkey。
    #[serde(rename = "regkey", skip_serializing)]
    pub legacy_regkey: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            server: PERSONAL_SERVER.into(),
            remote_allowed: false,
            name: String::new(),
            audio_device: DEFAULT_AUDIO_DEVICE.to_string(),
            audio_route: None,
            auto_reconnect: true,
            fingerprints: BTreeMap::new(),
            perm_in_keychain: false,
            dictation_enabled: cfg!(target_os = "macos"),
            dictation_mode: DEFAULT_DICTATION_MODE.to_string(),
            legacy_fingerprint: String::new(),
            legacy_regkey: String::new(),
        }
    }
}

impl AppConfig {
    pub fn apply_defaults(&mut self) {
        if self.server.trim().is_empty()
            || (tls_mode(&self.server) == TlsMode::Https
                && server_key(&self.server).ok().as_deref() == Some("voice.gpt60.com:443"))
        {
            self.server = PERSONAL_SERVER.into();
            self.remote_allowed = false;
        }
        if self.audio_device.trim().is_empty() {
            self.audio_device = DEFAULT_AUDIO_DEVICE.to_string();
        }
        if self.dictation_mode != "hold" && self.dictation_mode != "double" {
            self.dictation_mode = DEFAULT_DICTATION_MODE.to_string();
        }
    }
}

pub fn config_dir() -> Result<PathBuf, ConfigError> {
    let legacy = dirs::home_dir()
        .ok_or(ConfigError::HomeMissing)?
        .join(".config")
        .join("remote-voice");
    if cfg!(target_os = "windows") {
        let local = dirs::data_local_dir()
            .ok_or(ConfigError::HomeMissing)?
            .join("Remote Voice");
        if legacy.try_exists()? && !local.join("config.json").try_exists()? {
            return Err(ConfigError::LegacyDirectory);
        }
        return Ok(local);
    }
    if cfg!(target_os = "linux") && !legacy.try_exists()? {
        return Ok(dirs::config_dir()
            .ok_or(ConfigError::HomeMissing)?
            .join("remote-voice"));
    }
    Ok(legacy)
}

pub fn config_path() -> Result<PathBuf, ConfigError> {
    Ok(config_dir()?.join("config.json"))
}

pub fn load() -> Result<AppConfig, ConfigError> {
    let path = config_path()?;
    if !path.exists() {
        // 全新安装必须显式选路由；既有配置不补此标志，仍可按旧名称恢复。
        return Ok(AppConfig {
            audio_route: Some(serde_json::json!({"version": 1, "kind": "unconfigured"})),
            ..AppConfig::default()
        });
    }
    load_from(&path)
}

pub fn load_from(path: &Path) -> Result<AppConfig, ConfigError> {
    let content = fs::read_to_string(path)?;
    let mut config: AppConfig = serde_json::from_str(&content)?;
    config.apply_defaults();
    Ok(config)
}

pub fn save(config: &AppConfig) -> Result<(), ConfigError> {
    save_to(&config_path()?, config)
}

pub fn save_to(path: &Path, config: &AppConfig) -> Result<(), ConfigError> {
    let parent = path.parent().ok_or_else(|| {
        ConfigError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "配置文件没有父目录",
        ))
    })?;
    fs::create_dir_all(parent)?;
    set_mode(parent, 0o700)?;

    let tmp = parent.join(format!(
        ".config-{}-{}.tmp",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let bytes = serde_json::to_vec_pretty(config)?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let result = (|| {
        let mut file = options.open(&tmp)?;
        set_mode(&tmp, 0o600)?;
        file.write_all(&bytes)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        fs::rename(&tmp, path)?;
        Ok::<(), std::io::Error>(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map_err(ConfigError::Io)
}

/// TLS 信任策略（设计 docs/design/connection-simplify-20260919-overview.md §2.1）：
/// Auto=裸地址（默认用户形态）：先标准 CA+主机名验证，仅证书验证失败才回落 TOFU；
/// Strict=rvs:// 显式要求标准验证（逃生门，绝不回落）；Tofu=rv:// 旧行为（兼容旧配置）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TlsMode {
    Auto,
    Strict,
    Tofu,
    Https,
}

fn split_scheme(raw: &str) -> (&str, TlsMode) {
    let raw = raw.trim();
    match raw.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => (rest, TlsMode::Https),
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("rvs") => (rest, TlsMode::Strict),
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("rv") => (rest, TlsMode::Tofu),
        _ => (raw, TlsMode::Auto),
    }
}

pub fn tls_mode(raw: &str) -> TlsMode {
    split_scheme(raw).1
}

pub fn parse_server(raw: &str) -> Result<(String, u16), ConfigError> {
    let (value, mode) = split_scheme(raw);
    let (value, default_port) = if mode == TlsMode::Https {
        (value.strip_suffix('/').unwrap_or(value), 443)
    } else {
        (
            value.split('?').next().unwrap_or(value).trim(),
            DEFAULT_PORT,
        )
    };
    if value.is_empty() || value.chars().any(char::is_whitespace) {
        return Err(ConfigError::InvalidServer("地址为空或包含空格".to_string()));
    }

    let (host, port) = if let Some(rest) = value.strip_prefix('[') {
        let end = rest
            .find(']')
            .ok_or_else(|| ConfigError::InvalidServer("IPv6 地址缺少 ]".to_string()))?;
        let host = &rest[..end];
        let suffix = &rest[end + 1..];
        let port = if suffix.is_empty() {
            default_port
        } else if let Some(port) = suffix.strip_prefix(':') {
            parse_port(port)?
        } else {
            return Err(ConfigError::InvalidServer("端口格式错误".to_string()));
        };
        (host.to_string(), port)
    } else {
        let colon_count = value.matches(':').count();
        if colon_count == 1 {
            let (host, port) = value
                .rsplit_once(':')
                .ok_or_else(|| ConfigError::InvalidServer("端口格式错误".to_string()))?;
            (host.to_string(), parse_port(port)?)
        } else if colon_count > 1 {
            // 未加括号的 IPv6 只接受默认端口，带端口时应使用 [addr]:port。
            (value.to_string(), default_port)
        } else {
            (value.to_string(), default_port)
        }
    };

    if host.is_empty() || host.contains(['/', '?', '#', '@', '\\', '[', ']']) {
        return Err(ConfigError::InvalidServer("主机名格式错误".to_string()));
    }
    Ok((host, port))
}

fn parse_port(raw: &str) -> Result<u16, ConfigError> {
    raw.parse::<u16>()
        .ok()
        .filter(|port| *port > 0)
        .ok_or_else(|| ConfigError::InvalidServer("端口必须在 1-65535 之间".to_string()))
}

pub fn server_key(raw: &str) -> Result<String, ConfigError> {
    let (host, port) = parse_server(raw)?;
    if host.contains(':') {
        Ok(format!("[{}]:{}", host.to_lowercase(), port))
    } else {
        Ok(format!("{}:{}", host.to_lowercase(), port))
    }
}

pub fn trusted_fingerprint(config: &AppConfig, server: &str) -> String {
    let key = match server_key(server) {
        Ok(key) => key,
        Err(_) => return String::new(),
    };
    if let Some(value) = config.fingerprints.get(&key) {
        let normalized = normalize_fingerprint(value);
        if valid_fingerprint(&normalized) {
            return normalized;
        }
    }
    if !config.legacy_fingerprint.is_empty()
        && server_key(&config.server).ok().as_deref() == Some(key.as_str())
    {
        let normalized = normalize_fingerprint(&config.legacy_fingerprint);
        if valid_fingerprint(&normalized) {
            return normalized;
        }
    }
    String::new()
}

pub fn remember_fingerprint(
    config: &mut AppConfig,
    server: &str,
    fingerprint: &str,
) -> Result<(), ConfigError> {
    let normalized = normalize_fingerprint(fingerprint);
    if !valid_fingerprint(&normalized) {
        return Err(ConfigError::InvalidFingerprint);
    }
    let key = server_key(server)?;
    config.fingerprints.insert(key, normalized);
    Ok(())
}

/// 清除指定服务器的本地 TOFU 记录；调用方必须让用户明确触发此危险操作。
pub fn clear_fingerprint(config: &mut AppConfig, server: &str) -> Result<bool, ConfigError> {
    let key = server_key(server)?;
    let mut removed = config.fingerprints.remove(&key).is_some();
    if server_key(&config.server).ok().as_deref() == Some(key.as_str())
        && !config.legacy_fingerprint.is_empty()
    {
        config.legacy_fingerprint.clear();
        removed = true;
    }
    Ok(removed)
}

pub fn normalize_fingerprint(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ':' && *c != '-')
        .flat_map(char::to_lowercase)
        .collect()
}

pub fn valid_fingerprint(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn set_mode(path: &Path, mode: u32) -> Result<(), std::io::Error> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn personal_mode_requires_consent_and_preserves_custom_endpoints() {
        let mut cfg = AppConfig::default();
        assert!(personal(&cfg.server) && !cfg.remote_allowed);
        cfg.server = "HTTPS://voice.gpt60.com:443/".into();
        cfg.remote_allowed = true;
        cfg.apply_defaults();
        assert!(personal(&cfg.server) && !cfg.remote_allowed);
        cfg.server = "https://relay.example".into();
        cfg.apply_defaults();
        assert_eq!(cfg.server, "https://relay.example");
        assert!(!personal("voice-lz.github.ren:443"));
        assert!(!personal("https://voice-lz.github.ren:9443"));
    }

    #[test]
    fn dictation_defaults_to_hold_and_keeps_explicit_settings() {
        // 旧配置缺少联动字段时默认按住，用户主动关闭或选择双击的设置仍生效。
        let defaulted: AppConfig = serde_json::from_str(r#"{"server":"localhost:9432"}"#).unwrap();
        assert_eq!(defaulted.dictation_enabled, cfg!(target_os = "macos"));
        assert_eq!(defaulted.dictation_mode, "hold");

        let saved: AppConfig =
            serde_json::from_str(r#"{"dictation_enabled":false,"dictation_mode":"double"}"#)
                .unwrap();
        assert!(!saved.dictation_enabled);
        assert_eq!(saved.dictation_mode, "double");
    }

    #[test]
    fn server_keys_normalize_default_and_ipv6_ports() {
        assert_eq!(server_key("Relay.Example").unwrap(), "relay.example:9432");
        assert_eq!(server_key("[::1]:9440").unwrap(), "[::1]:9440");
        assert_eq!(
            server_key("rv://Relay.Example:9432?f=old").unwrap(),
            "relay.example:9432"
        );
    }

    #[test]
    fn tls_mode_parses_address_forms() {
        // 测试目的：HTTPS 保留严格模式和默认 443，同时兼容现有原生地址。
        assert_eq!(tls_mode("192.168.1.10:9432"), TlsMode::Auto);
        assert_eq!(tls_mode(" voice.example.com "), TlsMode::Auto);
        assert_eq!(tls_mode("RVS://voice.example.com:9432"), TlsMode::Strict);
        assert_eq!(tls_mode("rv://192.168.1.10:9432"), TlsMode::Tofu);
        assert_eq!(tls_mode("HTTPS://voice.example.com/"), TlsMode::Https);
        assert_eq!(
            server_key("HTTPS://voice.example.com/").unwrap(),
            "voice.example.com:443"
        );
        assert_eq!(server_key("https://[::1]:8443").unwrap(), "[::1]:8443");
        assert!(parse_server("https://voice.example.com/a").is_err());
        assert!(parse_server("https://voice.example.com?s=a").is_err());
    }

    #[test]
    fn config_roundtrip_is_private_and_keeps_tofu_by_server() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut config = AppConfig {
            server: "relay.example:9432".to_string(),
            ..Default::default()
        };
        remember_fingerprint(&mut config, "relay.example", &"a".repeat(64)).unwrap();
        save_to(&path, &config).unwrap();
        let loaded = load_from(&path).unwrap();
        assert_eq!(
            trusted_fingerprint(&loaded, "relay.example:9432"),
            "a".repeat(64)
        );
        assert_eq!(trusted_fingerprint(&loaded, "other.example:9432"), "");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn clear_fingerprint_only_removes_the_selected_server() {
        let mut config = AppConfig {
            server: "relay.example:9432".to_string(),
            ..Default::default()
        };
        remember_fingerprint(&mut config, "relay.example", &"a".repeat(64)).unwrap();
        remember_fingerprint(&mut config, "other.example", &"b".repeat(64)).unwrap();

        assert!(clear_fingerprint(&mut config, "relay.example").unwrap());
        assert_eq!(trusted_fingerprint(&config, "relay.example"), "");
        assert_eq!(
            trusted_fingerprint(&config, "other.example"),
            "b".repeat(64)
        );
        assert!(!clear_fingerprint(&mut config, "relay.example").unwrap());
    }
}
