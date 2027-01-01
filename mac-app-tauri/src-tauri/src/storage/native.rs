//! Linux 与 Windows 的凭据不能静默回退到文件。只记录来源，不持久化明文或密钥摘要。
use super::*;
use std::fs;
use std::path::PathBuf;

const UNAVAILABLE: &str = "系统凭据库不可用，请检查当前登录会话";
const INVALID: &str = "已存凭据无效，请恢复原来的凭据";
const DENIED: &str = "系统拒绝访问凭据，请检查权限或解锁凭据库";

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    fn entry(account: &str) -> Result<keyring::Entry, &'static str> {
        keyring::Entry::new(KEYCHAIN_SERVICE, account).map_err(|_| UNAVAILABLE)
    }
    fn error(value: keyring::Error) -> &'static str {
        match value {
            keyring::Error::NoStorageAccess(_) => DENIED,
            keyring::Error::BadEncoding(_) | keyring::Error::Ambiguous(_) => INVALID,
            _ => UNAVAILABLE,
        }
    }
    pub fn read(account: &str) -> Result<Option<String>, &'static str> {
        match entry(account)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(error(e)),
        }
    }
    pub fn write(account: &str, value: &str) -> bool {
        entry(account).is_ok_and(|item| item.set_password(value).is_ok())
    }
    pub fn delete(account: &str) -> bool {
        entry(account).is_ok_and(|item| {
            matches!(
                item.delete_credential(),
                Ok(()) | Err(keyring::Error::NoEntry)
            )
        })
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ACCESS_DENIED, ERROR_NOT_FOUND};
    use windows_sys::Win32::Security::Credentials::*;
    fn name(account: &str) -> Vec<u16> {
        format!("{KEYCHAIN_SERVICE}/{account}")
            .encode_utf16()
            .chain([0])
            .collect()
    }
    pub fn read(account: &str) -> Result<Option<String>, &'static str> {
        let name = name(account);
        let mut ptr = std::ptr::null_mut();
        // CredReadW 成功后复制字节，所有路径均用 CredFree 回收系统缓冲。
        unsafe {
            if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) == 0 {
                return match GetLastError() {
                    ERROR_NOT_FOUND => Ok(None),
                    ERROR_ACCESS_DENIED => Err(DENIED),
                    _ => Err(UNAVAILABLE),
                };
            }
            if ptr.is_null() {
                return Err(INVALID);
            }
            let entry = &*ptr;
            let len = entry.CredentialBlobSize;
            let result = if entry.CredentialBlob.is_null()
                || len == 0
                || len > CRED_MAX_CREDENTIAL_BLOB_SIZE
            {
                Err(INVALID)
            } else {
                String::from_utf8(
                    std::slice::from_raw_parts(entry.CredentialBlob, len as usize).to_vec(),
                )
                .map(Some)
                .map_err(|_| INVALID)
            };
            CredFree(ptr.cast());
            result
        }
    }
    pub fn write(account: &str, value: &str) -> bool {
        if value.is_empty() || value.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
            return false;
        }
        let mut name = name(account);
        let mut bytes = value.as_bytes().to_vec();
        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: name.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            CredentialBlob: bytes.as_mut_ptr(),
            CredentialBlobSize: bytes.len() as u32,
            ..Default::default()
        };
        unsafe { CredWriteW(&cred, 0) != 0 }
    }
    pub fn delete(account: &str) -> bool {
        let name = name(account);
        unsafe {
            CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) != 0
                || GetLastError() == ERROR_NOT_FOUND
        }
    }
}

fn marker(account: &str) -> Result<PathBuf, &'static str> {
    let dir = crate::config::config_dir().map_err(|_| UNAVAILABLE)?;
    Ok(dir.join(format!("stored-{account}")))
}

impl KeychainStore for SystemKeychain {
    fn get(&self, account: &str) -> Option<String> {
        self.checked(account).ok().flatten()
    }
    fn checked(&self, account: &str) -> Result<Option<String>, &'static str> {
        let value = platform::read(account)?;
        if value.is_none() && marker(account)?.try_exists().map_err(|_| UNAVAILABLE)? {
            return Err("曾保存的系统凭据缺失，已停止创建新身份，请先恢复凭据");
        }
        Ok(value)
    }
    fn allows_file(&self) -> bool {
        false
    }
    fn set(&self, account: &str, value: &str) -> bool {
        let Ok(path) = marker(account) else {
            return false;
        };
        if self.checked(account).is_err() || !platform::write(account, value) {
            return false;
        }
        if !matches!(platform::read(account),Ok(Some(stored)) if stored==value) {
            return false;
        }
        path.parent()
            .is_some_and(|dir| fs::create_dir_all(dir).is_ok())
            && fs::write(path, b"system-v1").is_ok()
    }
    fn delete(&self, account: &str) -> bool {
        let Ok(path) = marker(account) else {
            return false;
        };
        if !platform::delete(account) {
            return false;
        }
        match fs::remove_file(path) {
            Ok(()) => true,
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        }
    }
}
