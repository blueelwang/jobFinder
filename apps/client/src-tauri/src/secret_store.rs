//! 桌面端系统安全存储实现（macOS 钥匙串 / Windows 凭据管理器 / Linux Secret Service）。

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

/// 创建平台安全存储。
///
/// - Release 构建强制使用系统安全存储。
/// - Debug 构建默认同样使用系统安全存储；仅当显式设置 `JF_DEV_SECRET_STORE=memory` 时
///   切换为内存实现，方便高频重新签名调试（SPEC 第 11 节）。
pub fn create_secret_store() -> Arc<dyn SecretStore> {
    #[cfg(debug_assertions)]
    if std::env::var("JF_DEV_SECRET_STORE").as_deref() == Ok("memory") {
        return Arc::new(InMemorySecretStore::new());
    }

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
