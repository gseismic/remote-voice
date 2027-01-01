// 新站单独保存凭据。手机只接触配对秘密，不能取得 Mac 的设备密钥。
use crate::secrets;
use crate::storage::{KeychainStore, SystemKeychain};
use sha2::{Digest, Sha256};
use std::path::Path;

const ACCOUNT: &str = "personal-pairing-v1";

struct PairStore;
impl KeychainStore for PairStore {
    fn get(&self, _: &str) -> Option<String> {
        SystemKeychain.get(ACCOUNT)
    }
    fn checked(&self, _: &str) -> Result<Option<String>, &'static str> {
        SystemKeychain.checked(ACCOUNT)
    }
    fn allows_file(&self) -> bool {
        SystemKeychain.allows_file()
    }
    fn set(&self, _: &str, value: &str) -> bool {
        SystemKeychain.set(ACCOUNT, value)
    }
    fn delete(&self, _: &str) -> bool {
        SystemKeychain.delete(ACCOUNT)
    }
}

pub struct Pairing {
    pub key: String,
    pub secret: String,
}

impl Pairing {
    pub fn id(&self) -> String {
        format!("pair-{}", hex::encode(Sha256::digest(self.key.as_bytes())))
    }

    pub fn load(dir: &Path, reset: bool) -> Result<Self, String> {
        Self::load_from(&dir.join("pairing"), &PairStore, reset)
    }

    fn load_from(dir: &Path, store: &dyn KeychainStore, reset: bool) -> Result<Self, String> {
        let old = secrets::load_checked(dir, store).map_err(|e| e.to_string())?;
        let mut raw = match old.as_ref() {
            Some(s) if s.len() == 96 && s.bytes().all(|b| b.is_ascii_hexdigit()) => s.clone(),
            Some(_) if !reset => return Err("本机配对数据不可用，请重置配对".into()),
            _ => hex::encode(rand::random::<[u8; 32]>()),
        };
        if reset || raw.len() == 64 {
            raw.truncate(64);
            raw.push_str(&hex::encode(rand::random::<[u8; 16]>()));
            secrets::save_permanent(dir, store, &raw).map_err(|e| e.to_string())?;
            if secrets::load_checked(dir, store)
                .map_err(|e| e.to_string())?
                .as_ref()
                != Some(&raw)
            {
                return Err("保存配对失败，请检查钥匙串权限".into());
            }
        }
        Ok(Self {
            key: raw[..64].into(),
            secret: raw[64..].into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct FileOnly;
    impl KeychainStore for FileOnly {
        fn get(&self, _: &str) -> Option<String> {
            None
        }
        fn checked(&self, _: &str) -> Result<Option<String>, &'static str> {
            SystemKeychain.checked(ACCOUNT)
        }
        fn allows_file(&self) -> bool {
            SystemKeychain.allows_file()
        }
        fn set(&self, _: &str, _: &str) -> bool {
            false
        }
        fn delete(&self, _: &str) -> bool {
            true
        }
    }

    #[test]
    fn pairing_survives_restart_and_rotation_only_changes_phone_access() {
        let dir = tempfile::tempdir().unwrap();
        let load = |reset| Pairing::load_from(dir.path(), &FileOnly, reset).unwrap();
        let first = load(false);
        assert_eq!(first.secret, load(false).secret);
        let next = load(true);
        assert_eq!(next.id(), first.id());
        assert_ne!(first.secret, next.secret);
        assert_eq!(next.secret, load(false).secret);
        assert_eq!(first.id().len(), 69);
    }
}
