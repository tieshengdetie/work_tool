use crate::models::{
    AppResult, HistoryItem, LocalPreferences, QueryEnvironment, SharedState, StudentApiCredentials,
};
use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::OnceLock,
};

const DATA_FILE: &str = "worktool-config.json";
const DIRECTORY_FILE: &str = "storage-directory.json";

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiskData {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    preferences: LocalPreferences,
    #[serde(default)]
    connections: BTreeMap<String, String>,
    #[serde(default)]
    student_api: Option<String>,
    #[serde(default)]
    production_student_api: Option<String>,
    #[serde(default)]
    favorites: Vec<String>,
    #[serde(default)]
    history: Vec<HistoryItem>,
    #[serde(default)]
    plugin_data: BTreeMap<String, BTreeMap<String, Value>>,
}
pub struct LocalStore {
    path: PathBuf,
    default_directory: PathBuf,
    data: DiskData,
    key_account: String,
    key_cache: OnceLock<Vec<u8>>,
}
impl LocalStore {
    pub fn open(default_directory: PathBuf) -> AppResult<Self> {
        fs::create_dir_all(&default_directory).map_err(|_| "无法创建本机配置目录")?;
        let configured = match fs::read(default_directory.join(DIRECTORY_FILE)) {
            Ok(bytes) => Some(
                serde_json::from_slice::<PathBuf>(&bytes).map_err(|_| "本机存储目录设置无效")?,
            ),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return Err("无法读取本机存储目录设置".into()),
        };
        let path = configured
            .as_ref()
            .unwrap_or(&default_directory)
            .join(DATA_FILE);
        let data = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice::<DiskData>(&bytes)
                .map_err(|_| "本机配置文件格式不正确，请检查用户数据目录")?,
            Err(error) if configured.is_none() && error.kind() == std::io::ErrorKind::NotFound => {
                DiskData {
                    version: 1,
                    ..Default::default()
                }
            }
            Err(_) => return Err("无法读取本机配置，请检查目录权限".into()),
        };
        if data.version > 1 {
            return Err("本机配置版本较新，请更新应用".into());
        }
        let digest = format!(
            "{:x}",
            Sha256::digest(default_directory.to_string_lossy().as_bytes())
        );
        Ok(Self {
            path,
            default_directory,
            data,
            key_account: format!("config-key-{}", &digest[..24]),
            key_cache: OnceLock::new(),
        })
    }
    pub fn directory(&self) -> &Path {
        self.path.parent().unwrap()
    }
    pub fn relocate(&mut self, directory: &Path) -> AppResult<()> {
        let directory = directory.canonicalize().map_err(|_| "无法访问选中的目录")?;
        if self.directory().canonicalize().ok().as_ref() == Some(&directory) {
            return Ok(());
        }
        let next = directory.join(DATA_FILE);
        let pointer = self.default_directory.join(DIRECTORY_FILE);
        let encoded = serde_json::to_vec(&directory).map_err(|_| "无法保存存储目录")?;
        let content = serde_json::to_vec_pretty(&self.data).map_err(|_| "无法编码本机配置")?;
        staged_file(&next, &content)?
            .persist_noclobber(&next)
            .map_err(|_| "无法创建数据文件，若目录已有 WorkTool 数据，请选择其他目录")?;
        if let Err(error) = staged_file(&pointer, &encoded).and_then(|file| {
            file.persist(&pointer)
                .map(|_| ())
                .map_err(|_| "无法启用新存储目录".into())
        }) {
            let _ = fs::remove_file(&next);
            return Err(error);
        }
        let previous = std::mem::replace(&mut self.path, next);
        // Keep a recoverable copy and free the old filename for a future move back.
        if let Ok(backup) = tempfile::Builder::new()
            .prefix("worktool-storage-backup-")
            .tempdir_in(previous.parent().unwrap())
        {
            if fs::rename(&previous, backup.path().join(DATA_FILE)).is_ok() {
                let _ = backup.keep();
            }
        }
        Ok(())
    }
    fn key(&self, create: bool) -> AppResult<Vec<u8>> {
        self.cached_key(|| {
            let entry = keyring::Entry::new("com.worktool.desktop", &self.key_account)
                .map_err(|_| "系统凭据存储不可用")?;
            match entry.get_secret() {
                Ok(key) if key.len() == 32 => Ok(key),
                Err(keyring::Error::NoEntry)
                    if create
                        && self.data.student_api.is_none()
                        && self.data.production_student_api.is_none() =>
                {
                    let mut key = vec![0; 32];
                    OsRng.fill_bytes(&mut key);
                    entry
                        .set_secret(&key)
                        .map_err(|_| "无法保存系统加密密钥，连接信息尚未保存")?;
                    Ok(key)
                }
                _ => Err("无法读取本机加密密钥，请在设置中移除旧连接后重新配置".into()),
            }
        })
    }
    fn cached_key(&self, load: impl FnOnce() -> AppResult<Vec<u8>>) -> AppResult<Vec<u8>> {
        if let Some(key) = self.key_cache.get() {
            return Ok(key.clone());
        }
        let key = load()?;
        // LocalStore 由 AppContext 的互斥锁保护；授权后仅在本次运行内复用密钥，
        // 避免状态轮询、窗口聚焦和各插件读取同一条钥匙串记录时重复弹窗。
        let _ = self.key_cache.set(key.clone());
        Ok(key)
    }
    fn write(&self, data: &DiskData) -> AppResult<()> {
        let content = serde_json::to_vec_pretty(data).map_err(|_| "无法编码本机配置")?;
        staged_file(&self.path, &content)?
            .persist(&self.path)
            .map_err(|_error| {
                #[cfg(debug_assertions)]
                eprintln!("本机配置文件替换失败: {}", _error.error);
                "无法替换本机配置文件"
            })?;
        Ok(())
    }
    pub fn preferences(&self) -> LocalPreferences {
        self.data.preferences.clone()
    }
    pub fn student_api(
        &self,
        environment: QueryEnvironment,
    ) -> AppResult<Option<StudentApiCredentials>> {
        let encrypted = match environment {
            QueryEnvironment::Test => &self.data.student_api,
            QueryEnvironment::Production => &self.data.production_student_api,
        };
        let Some(encrypted) = encrypted else {
            return Ok(None);
        };
        let plain = decrypt(&self.key(false)?, encrypted)?;
        serde_json::from_slice(&plain)
            .map(Some)
            .map_err(|_| "接口认证配置无法读取，请重新配置".into())
    }
    pub fn save_student_api(
        &mut self,
        credentials: &StudentApiCredentials,
        environment: QueryEnvironment,
    ) -> AppResult<()> {
        credentials.validate()?;
        let key = self.key(true)?;
        let plain = serde_json::to_vec(credentials).map_err(|_| "接口认证配置格式不正确")?;
        let mut next = self.data.clone();
        let encrypted = Some(encrypt(&key, &plain)?);
        match environment {
            QueryEnvironment::Test => next.student_api = encrypted,
            QueryEnvironment::Production => next.production_student_api = encrypted,
        }
        self.write(&next)?;
        self.data = next;
        Ok(())
    }
    pub fn set_preferences(&mut self, value: LocalPreferences) -> AppResult<()> {
        let mut next = self.data.clone();
        next.preferences = value;
        self.write(&next)?;
        self.data = next;
        Ok(())
    }
    pub fn has_legacy_database(&self) -> bool {
        self.data.connections.contains_key("app")
    }

    pub fn shared(&self) -> SharedState {
        SharedState {
            favorites: self.data.favorites.clone(),
            history: self.data.history.clone(),
        }
    }

    pub fn favorite(&mut self, id: &str, value: bool) -> AppResult<()> {
        let mut next = self.data.clone();
        next.favorites.retain(|item| item != id);
        if value {
            next.favorites.push(id.to_owned());
        }
        self.write(&next)?;
        self.data = next;
        Ok(())
    }

    pub fn record(&mut self, id: &str) -> AppResult<()> {
        let mut next = self.data.clone();
        let next_id = next.history.iter().map(|item| item.id).max().unwrap_or(0) + 1;
        next.history.insert(
            0,
            HistoryItem {
                id: next_id,
                plugin_id: id.to_owned(),
                action: "打开工具".into(),
                created_at: chrono::Utc::now().to_rfc3339(),
            },
        );
        next.history.truncate(30);
        self.write(&next)?;
        self.data = next;
        Ok(())
    }

    pub fn plugin_get(&self, id: &str, key: &str) -> Value {
        self.data
            .plugin_data
            .get(id)
            .and_then(|values| values.get(key))
            .cloned()
            .unwrap_or(Value::Null)
    }

    pub fn clear_plugin_data(&mut self, id: &str) -> AppResult<()> {
        let mut next = self.data.clone();
        next.plugin_data.remove(id);
        self.write(&next)?;
        self.data = next;
        Ok(())
    }

    pub fn plugin_set(&mut self, id: &str, key: &str, value: Value) -> AppResult<()> {
        let mut next = self.data.clone();
        next.plugin_data
            .entry(id.to_owned())
            .or_default()
            .insert(key.to_owned(), value);
        self.write(&next)?;
        self.data = next;
        Ok(())
    }
}
pub(crate) fn staged_file(path: &Path, content: &[u8]) -> AppResult<tempfile::NamedTempFile> {
    let directory = path.parent().ok_or("无效的配置目录")?;
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(|_| "无法写入本机配置")?;
    file.write_all(content).map_err(|_| "无法写入本机配置")?;
    file.as_file()
        .sync_all()
        .map_err(|_| "无法持久化本机配置")?;
    Ok(file)
}
fn encrypt(key: &[u8], plain: &[u8]) -> AppResult<String> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| "加密密钥格式不正确")?;
    let mut nonce = [0; 12];
    OsRng.fill_bytes(&mut nonce);
    let encrypted = cipher
        .encrypt(Nonce::from_slice(&nonce), plain)
        .map_err(|_| "连接配置加密失败")?;
    Ok(STANDARD.encode([nonce.to_vec(), encrypted].concat()))
}
fn decrypt(key: &[u8], encrypted: &str) -> AppResult<Vec<u8>> {
    let bytes = STANDARD.decode(encrypted).map_err(|_| "连接配置密文损坏")?;
    if bytes.len() < 28 {
        return Err("连接配置密文损坏".into());
    }
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| "加密密钥格式不正确")?;
    cipher
        .decrypt(Nonce::from_slice(&bytes[..12]), &bytes[12..])
        .map_err(|_| "本机连接配置无法解密，请重新填写连接信息".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authorized_key_is_reused_for_api_without_another_keyring_read() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = LocalStore::open(directory.path().into()).unwrap();
        let reads = std::cell::Cell::new(0);
        let load = || {
            reads.set(reads.get() + 1);
            Ok(vec![7; 32])
        };
        assert_eq!(store.cached_key(load).unwrap(), vec![7; 32]);
        assert_eq!(store.cached_key(load).unwrap(), vec![7; 32]);
        assert_eq!(reads.get(), 1);

        let credentials = StudentApiCredentials {
            token: "test-token".into(),
            user_id: "123".into(),
            user_type: "1".into(),
            platform: "4".into(),
        };
        store
            .save_student_api(&credentials, QueryEnvironment::Test)
            .unwrap();
        for _ in 0..3 {
            assert_eq!(
                store
                    .student_api(QueryEnvironment::Test)
                    .unwrap()
                    .unwrap()
                    .token,
                "test-token"
            );
        }
        let content = fs::read_to_string(&store.path).unwrap();
        assert!(!content.contains("test-token"));
        assert!(LocalStore::open(directory.path().into())
            .unwrap()
            .key_cache
            .get()
            .is_none());
    }
    #[test]
    fn denied_keyring_access_can_be_retried_without_caching_the_failure() {
        let directory = tempfile::tempdir().unwrap();
        let store = LocalStore::open(directory.path().into()).unwrap();
        assert!(store.cached_key(|| Err("access denied".into())).is_err());
        assert_eq!(store.cached_key(|| Ok(vec![7; 32])).unwrap(), vec![7; 32]);
    }
    #[test]
    fn credentials_are_authenticated_and_use_random_nonces() {
        let key = [7; 32];
        let plain = b"database-password";
        let first = encrypt(&key, plain).unwrap();
        let second = encrypt(&key, plain).unwrap();
        assert_ne!(first, second);
        assert_eq!(decrypt(&key, &first).unwrap(), plain);
        assert!(decrypt(&[8; 32], &first).is_err());
        let mut corrupted = STANDARD.decode(&first).unwrap();
        corrupted[15] ^= 1;
        assert!(decrypt(&key, &STANDARD.encode(corrupted)).is_err());
    }
    #[test]
    fn preferences_survive_atomic_replacement_without_credentials() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = LocalStore::open(directory.path().into()).unwrap();
        let mut prefs = store.preferences();
        prefs.floating = false;
        store.set_preferences(prefs.clone()).unwrap();
        prefs.shortcut = "Alt+Space".into();
        store.set_preferences(prefs).unwrap();
        let reopened = LocalStore::open(directory.path().into()).unwrap();
        assert!(!reopened.preferences().floating);
        assert_eq!(reopened.preferences().shortcut, "Alt+Space");
    }
    #[test]
    fn relocating_preserves_credentials_and_resumes_writes_after_reopen() {
        let original = tempfile::tempdir().unwrap();
        let chosen = tempfile::tempdir().unwrap();
        let mut store = LocalStore::open(original.path().into()).unwrap();
        let key_account = store.key_account.clone();
        let key = [7; 32];
        store.key_cache.set(key.to_vec()).unwrap();
        let credentials = StudentApiCredentials {
            token: "test-token".into(),
            user_id: "20".into(),
            user_type: "100".into(),
            platform: "4".into(),
        };
        store
            .save_student_api(&credentials, QueryEnvironment::Test)
            .unwrap();
        store
            .plugin_set("calendar", "test", serde_json::json!([1]))
            .unwrap();
        store.relocate(chosen.path()).unwrap();
        let mut store = LocalStore::open(original.path().into()).unwrap();
        assert_eq!(store.directory(), chosen.path().canonicalize().unwrap());
        assert_eq!(store.key_account, key_account);
        store.key_cache.set(key.to_vec()).unwrap();
        assert_eq!(
            store
                .student_api(QueryEnvironment::Test)
                .unwrap()
                .unwrap()
                .token,
            "test-token"
        );
        assert_eq!(store.plugin_get("calendar", "test"), serde_json::json!([1]));
        store.favorite("calendar", true).unwrap();
        store.relocate(original.path()).unwrap();
        let store = LocalStore::open(original.path().into()).unwrap();
        assert_eq!(store.directory(), original.path().canonicalize().unwrap());
        assert_eq!(store.shared().favorites, ["calendar"]);
    }
    #[test]
    fn relocating_never_overwrites_an_existing_data_file() {
        let original = tempfile::tempdir().unwrap();
        let chosen = tempfile::tempdir().unwrap();
        let existing = chosen.path().join(DATA_FILE);
        fs::write(&existing, b"existing").unwrap();
        let mut store = LocalStore::open(original.path().into()).unwrap();
        assert!(store.relocate(chosen.path()).is_err());
        assert_eq!(fs::read(existing).unwrap(), b"existing");
        assert_eq!(store.directory(), original.path());
    }
    #[test]
    fn shared_data_and_plugin_data_survive_reopen_without_credentials() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = LocalStore::open(directory.path().into()).unwrap();

        store.favorite("calendar", true).unwrap();
        store.favorite("question-lookup", true).unwrap();
        store.favorite("calendar", false).unwrap();
        store.record("question-lookup").unwrap();
        store
            .plugin_set(
                "question-lookup",
                "lastQuery",
                serde_json::json!({ "id": 42 }),
            )
            .unwrap();

        let reopened = LocalStore::open(directory.path().into()).unwrap();
        let shared = reopened.shared();
        assert_eq!(shared.favorites, vec!["question-lookup"]);
        assert_eq!(shared.history.len(), 1);
        assert_eq!(shared.history[0].plugin_id, "question-lookup");
        assert_eq!(
            reopened.plugin_get("question-lookup", "lastQuery"),
            serde_json::json!({ "id": 42 })
        );
        assert_eq!(reopened.plugin_get("missing", "key"), Value::Null);
    }
    #[test]
    fn legacy_database_is_detected_without_decrypting_the_profile() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(
            directory.path().join(DATA_FILE),
            r#"{"version":1,"connections":{"app":"old-ciphertext"}}"#,
        )
        .unwrap();
        assert!(LocalStore::open(directory.path().into())
            .unwrap()
            .has_legacy_database());
    }
    #[test]
    fn api_ciphertext_survives_preference_changes_and_old_configs_remain_readable() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("worktool-config.json");
        fs::write(&path, r#"{"version":1,"connections":{}}"#).unwrap();
        let mut store = LocalStore::open(directory.path().into()).unwrap();
        assert!(store.student_api(QueryEnvironment::Test).unwrap().is_none());
        assert!(store
            .student_api(QueryEnvironment::Production)
            .unwrap()
            .is_none());
        store.data.student_api = Some("encrypted-api-credentials".into());
        // 正式环境缺少配置时不可借用测试令牌，也不应尝试解密测试配置。
        assert!(store
            .student_api(QueryEnvironment::Production)
            .unwrap()
            .is_none());
        store.data.production_student_api = Some("encrypted-production-api-credentials".into());
        store.set_preferences(LocalPreferences::default()).unwrap();
        let reopened = LocalStore::open(directory.path().into()).unwrap();
        assert_eq!(
            reopened.data.student_api.as_deref(),
            Some("encrypted-api-credentials")
        );
        assert_eq!(
            reopened.data.production_student_api.as_deref(),
            Some("encrypted-production-api-credentials")
        );
    }
    #[test]
    #[ignore = "需要访问当前用户的系统凭据库"]
    fn credentials_roundtrip_through_os_keyring() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = LocalStore::open(directory.path().into()).unwrap();
        let entry = keyring::Entry::new("com.worktool.desktop", &store.key_account).unwrap();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let credentials = StudentApiCredentials {
                token: "test-token".into(),
                user_id: "123".into(),
                user_type: "1".into(),
                platform: "4".into(),
            };
            store
                .save_student_api(&credentials, QueryEnvironment::Test)
                .unwrap();
            let bytes = fs::read_to_string(&store.path).unwrap();
            assert!(!bytes.contains("test-token"));
            let reopened = LocalStore::open(directory.path().into()).unwrap();
            assert_eq!(
                reopened
                    .student_api(QueryEnvironment::Test)
                    .unwrap()
                    .unwrap()
                    .token,
                credentials.token
            );
        }));
        let _ = entry.delete_credential();
        if let Err(error) = result {
            std::panic::resume_unwind(error);
        }
    }
}
