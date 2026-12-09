//! 桌面端系统安全存储实现（macOS 钥匙串 / Windows 凭据管理器 / Linux Secret Service）。
//!
//! - Release 构建强制使用系统安全存储（macOS Keychain / Windows Credential Manager / Linux Secret Service）。
//! - Debug 开发构建（`tauri dev`）在每次重新编译 Rust 后会生成新的临时签名（ad-hoc CDHash），
//!   macOS 钥匙串会因此拒绝读取旧编译产物写入的 Key。因此 Debug 构建默认使用位于应用数据目录、
//!   权限 `0600` 的独立密钥文件（绝不写入 SQLite、日志或前端存储），并透明回退读取系统钥匙串；
//!   亦可通过 `JF_DEV_SECRET_STORE=memory|keyring` 显式覆盖。

use std::path::Path;
use std::sync::Arc;

use jf_core::ports::{InMemorySecretStore, SecretError, SecretStore};

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
const SERVICE_NAME: &str = "io.jobfinder.client";

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub struct KeyringSecretStore;

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
impl SecretStore for KeyringSecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
        let entry = keyring::Entry::new(SERVICE_NAME, key)
            .map_err(|e| SecretError(format!("keyring init failed: {e}")))?;
        match entry.get_password() {
            Ok(val) => Ok(Some(val)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(SecretError(format!("keyring read failed: {e}"))),
        }
    }

    fn set(&self, key: &str, value: &str) -> Result<(), SecretError> {
        let entry = keyring::Entry::new(SERVICE_NAME, key)
            .map_err(|e| SecretError(format!("keyring init failed: {e}")))?;
        entry
            .set_password(value)
            .map_err(|e| SecretError(format!("keyring write failed: {e}")))
    }

    fn delete(&self, key: &str) -> Result<(), SecretError> {
        let entry = keyring::Entry::new(SERVICE_NAME, key)
            .map_err(|e| SecretError(format!("keyring init failed: {e}")))?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(SecretError(format!("keyring delete failed: {e}"))),
        }
    }
}

#[cfg(debug_assertions)]
mod dev_store {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    use jf_core::ports::{SecretError, SecretStore};

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    use super::KeyringSecretStore;

    /// 开发构建专用的持久化安全存储（独立 `0600` 文件 + 钥匙串透明迁移回退），
    /// 避免每次 `tauri dev` 重编译导致 macOS Keychain ACL 失效。
    pub struct DevHybridSecretStore {
        file_path: PathBuf,
        lock: Mutex<()>,
    }

    impl DevHybridSecretStore {
        pub fn new(data_dir: &Path) -> Self {
            Self {
                file_path: data_dir.join(".dev-secrets.json"),
                lock: Mutex::new(()),
            }
        }

        fn read_map(&self) -> Result<BTreeMap<String, String>, SecretError> {
            match std::fs::read_to_string(&self.file_path) {
                Ok(raw) => serde_json::from_str(&raw)
                    .map_err(|e| SecretError(format!("dev secret file parse failed: {e}"))),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
                Err(e) => Err(SecretError(format!("dev secret file read failed: {e}"))),
            }
        }

        fn write_map(&self, map: &BTreeMap<String, String>) -> Result<(), SecretError> {
            if let Some(parent) = self.file_path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| SecretError(format!("dev secret dir create failed: {e}")))?;
            }
            let payload = serde_json::to_string_pretty(map)
                .map_err(|e| SecretError(format!("dev secret serialize failed: {e}")))?;
            std::fs::write(&self.file_path, payload)
                .map_err(|e| SecretError(format!("dev secret file write failed: {e}")))?;

            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let perms = std::fs::Permissions::from_mode(0o600);
                let _ = std::fs::set_permissions(&self.file_path, perms);
            }

            Ok(())
        }
    }

    impl SecretStore for DevHybridSecretStore {
        fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
            let _guard = self
                .lock
                .lock()
                .map_err(|e| SecretError(format!("dev secret lock poisoned: {e}")))?;

            let mut map = self.read_map()?;
            if let Some(val) = map.get(key) {
                return Ok(Some(val.clone()));
            }

            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            {
                match KeyringSecretStore.get(key) {
                    Ok(Some(val)) => {
                        map.insert(key.to_string(), val.clone());
                        let _ = self.write_map(&map);
                        Ok(Some(val))
                    }
                    Ok(None) => Ok(None),
                    Err(err) => Err(err),
                }
            }

            #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
            {
                Ok(None)
            }
        }

        fn set(&self, key: &str, value: &str) -> Result<(), SecretError> {
            let _guard = self
                .lock
                .lock()
                .map_err(|e| SecretError(format!("dev secret lock poisoned: {e}")))?;

            let mut map = self.read_map()?;
            map.insert(key.to_string(), value.to_string());
            self.write_map(&map)?;

            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            {
                let _ = KeyringSecretStore.set(key, value);
            }

            Ok(())
        }

        fn delete(&self, key: &str) -> Result<(), SecretError> {
            let _guard = self
                .lock
                .lock()
                .map_err(|e| SecretError(format!("dev secret lock poisoned: {e}")))?;

            let mut map = self.read_map()?;
            if map.remove(key).is_some() {
                self.write_map(&map)?;
            }

            #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
            {
                let _ = KeyringSecretStore.delete(key);
            }

            Ok(())
        }
    }
}

/// 创建平台安全存储。
pub fn create_secret_store(data_dir: &Path) -> Arc<dyn SecretStore> {
    #[cfg(debug_assertions)]
    {
        match std::env::var("JF_DEV_SECRET_STORE").as_deref() {
            Ok("memory") => return Arc::new(InMemorySecretStore::new()),
            Ok("keyring") => {}
            _ => return Arc::new(dev_store::DevHybridSecretStore::new(data_dir)),
        }
    }

    let _ = data_dir;

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        Arc::new(KeyringSecretStore)
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        // Android / iOS 将在移动端阶段接入平台 Keystore / Keychain
        Arc::new(InMemorySecretStore::new())
    }
}
