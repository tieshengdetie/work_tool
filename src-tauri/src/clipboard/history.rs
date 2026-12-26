use crate::{local::staged_file, models::AppResult};
use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use zeroize::Zeroizing;

pub const MIB: usize = 1024 * 1024;
const MAX_ITEM: usize = 32 * MIB;
const MAX_TOTAL: usize = 512 * MIB;
const HEADER: &[u8] = b"WTCLIP1";

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    #[default]
    Paste,
    Copy,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub recording: bool,
    pub max_items: usize,
    pub max_mib: usize,
    pub enter: Action,
    pub double_click: Action,
    pub separator: String,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            recording: false,
            max_items: 500,
            max_mib: 128,
            enter: Action::Paste,
            double_click: Action::Paste,
            separator: "\n".into(),
        }
    }
}
impl Preferences {
    pub fn validate(&self) -> AppResult<()> {
        if !(1..=5000).contains(&self.max_items) || !(1..=256).contains(&self.max_mib) {
            return Err("历史上限须为 1～5000 条、1～256 MiB".into());
        }
        if self.separator.len() > 256 || self.separator.contains('\0') {
            return Err("分隔符最多 256 字节，且不能包含空字符".into());
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreferencePatch {
    recording: Option<bool>,
    max_items: Option<usize>,
    max_mib: Option<usize>,
    enter: Option<Action>,
    double_click: Option<Action>,
    separator: Option<String>,
}

impl PreferencePatch {
    pub fn apply(self, existing: &mut Preferences) -> AppResult<()> {
        if let Some(value) = self.recording {
            existing.recording = value;
        }
        if let Some(value) = self.max_items {
            existing.max_items = value;
        }
        if let Some(value) = self.max_mib {
            existing.max_mib = value;
        }
        if let Some(value) = self.enter {
            existing.enter = value;
        }
        if let Some(value) = self.double_click {
            existing.double_click = value;
        }
        if let Some(value) = self.separator {
            existing.separator = value;
        }
        existing.validate()
    }
}

mod base64_png {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use serde::{de::Error, Deserialize, Deserializer, Serializer};
    use std::{borrow::Cow, sync::Arc};

    pub fn serialize<S: Serializer>(bytes: &Arc<[u8]>, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&STANDARD.encode(bytes.as_ref()))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Arc<[u8]>, D::Error> {
        let encoded = Cow::<'de, str>::deserialize(deserializer)?;
        STANDARD
            .decode(encoded.as_ref())
            .map(Arc::<[u8]>::from)
            .map_err(|_| D::Error::custom("invalid base64 png"))
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Content {
    Text {
        text: String,
        characters: usize,
    },
    Image {
        #[serde(with = "base64_png")]
        png: Arc<[u8]>,
        width: u32,
        height: u32,
    },
    Files {
        paths: Vec<PathBuf>,
    },
}
impl Content {
    pub fn text(text: String) -> Self {
        let characters = text.chars().count();
        Self::Text { text, characters }
    }
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Text { .. } => "text",
            Self::Image { .. } => "image",
            Self::Files { .. } => "files",
        }
    }
    fn bytes(&self) -> usize {
        match self {
            Self::Text { text, .. } => text.len(),
            Self::Image { png, .. } => png.len(),
            Self::Files { paths } => paths.iter().map(|path| path.as_os_str().len() + 1).sum(),
        }
    }
    fn digest(&self) -> String {
        let mut hash = Sha256::new();
        hash.update(self.kind());
        match self {
            Self::Text { text, .. } => hash.update(text),
            // 保持与既有历史条目完全一致的 SHA-256 摘要，避免升级后重复记录同一张收藏图片。
            Self::Image { png, .. } => hash.update(STANDARD.encode(png.as_ref())),
            Self::Files { paths } => {
                for path in paths {
                    let path = path.as_os_str().as_encoded_bytes();
                    hash.update((path.len() as u64).to_le_bytes());
                    hash.update(path);
                }
            }
        }
        format!("{:x}", hash.finalize())
    }
    fn matches(&self, query: &str) -> bool {
        match self {
            Self::Text { text, .. } => text.to_lowercase().contains(query),
            Self::Image { .. } => false,
            Self::Files { paths } => paths
                .iter()
                .any(|path| path.to_string_lossy().to_lowercase().contains(query)),
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Entry {
    pub id: String,
    pub time: i64,
    pub starred: bool,
    content: Arc<Content>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    id: String,
    time: i64,
    starred: bool,
    kind: &'static str,
    title: String,
    count: usize,
    width: u32,
    height: u32,
}
impl Entry {
    fn summary(&self) -> Summary {
        let (title, count, width, height) = match self.content.as_ref() {
            Content::Text { text, characters } => {
                (text.chars().take(180).collect(), *characters, 0, 0)
            }
            Content::Image { width, height, .. } => ("图像".into(), 1, *width, *height),
            Content::Files { paths } => {
                let title = paths.first().map(|path| {
                    path.file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy()
                });
                (title.unwrap_or_default().into_owned(), paths.len(), 0, 0)
            }
        };
        Summary {
            id: self.id.clone(),
            time: self.time,
            starred: self.starred,
            kind: self.content.kind(),
            title,
            count,
            width,
            height,
        }
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct History {
    pub preferences: Preferences,
    pub entries: Vec<Entry>,
    pub shortcuts: super::Shortcuts,
    pub bounds: Option<super::Bounds>,
}
impl History {
    pub fn record(&mut self, content: Content, time: i64) -> bool {
        let bytes = content.bytes();
        if bytes == 0 || bytes > MAX_ITEM {
            return false;
        }
        let id = content.digest();
        let previous = self.entries.iter().position(|entry| entry.id == id);
        let starred = previous.is_some_and(|index| self.entries[index].starred);
        let favorites: usize = self
            .entries
            .iter()
            .filter(|entry| entry.starred)
            .map(|entry| entry.content.bytes())
            .sum();
        if !starred && (bytes > self.preferences.max_mib * MIB || bytes + favorites > MAX_TOTAL) {
            return false;
        }
        if let Some(index) = previous {
            let mut entry = self.entries.remove(index);
            entry.time = time;
            self.entries.insert(0, entry);
        } else {
            self.entries.insert(
                0,
                Entry {
                    id,
                    time,
                    starred,
                    content: Arc::new(content),
                },
            );
        }
        self.trim();
        true
    }

    pub fn trim(&mut self) {
        let mut ordinary = 0;
        let mut size = 0;
        let favorites: usize = self
            .entries
            .iter()
            .filter(|entry| entry.starred)
            .map(|entry| entry.content.bytes())
            .sum();
        let limit = (self.preferences.max_mib * MIB).min(MAX_TOTAL.saturating_sub(favorites));
        self.entries.retain(|entry| {
            if entry.starred {
                return true;
            }
            let bytes = entry.content.bytes();
            ordinary += 1;
            size += bytes;
            ordinary <= self.preferences.max_items && size <= limit
        });
    }

    pub fn list(&self, category: &str, query: &str, offset: usize) -> Vec<Summary> {
        let query = query.trim().to_lowercase();
        self.entries
            .iter()
            .filter(|entry| {
                (match category {
                    "all" => true,
                    "starred" => entry.starred,
                    kind => entry.content.kind() == kind,
                }) && (query.is_empty() || entry.content.matches(&query))
            })
            .skip(offset)
            .take(100)
            .map(Entry::summary)
            .collect()
    }

    pub fn resolve(&self, ids: &[String]) -> AppResult<Vec<Arc<Content>>> {
        if ids.is_empty() || ids.len() > 5000 {
            return Err("请先选择历史条目".into());
        }
        let mut seen = HashSet::new();
        ids.iter()
            .filter(|id| seen.insert(*id))
            .map(|id| {
                self.entries
                    .iter()
                    .find(|entry| entry.id == *id)
                    .map(|entry| entry.content.clone())
                    .ok_or_else(|| "所选条目已被删除或超出历史上限，请重新选择".into())
            })
            .collect()
    }
}

pub fn combine(items: &[Arc<Content>], separator: &str) -> AppResult<Arc<Content>> {
    if let [item] = items {
        return Ok(item.clone());
    }
    match items.first().map(Arc::as_ref) {
        Some(Content::Text { .. }) => {
            let parts = items
                .iter()
                .map(|item| match item.as_ref() {
                    Content::Text { text, .. } => Ok(text.as_str()),
                    _ => Err("混合选择无法一次复制或粘贴，请按类型分别选择"),
                })
                .collect::<Result<Vec<_>, _>>()?;
            let total = parts.iter().map(|text| text.len()).sum::<usize>()
                + separator.len() * (parts.len() - 1);
            if total > MAX_ITEM {
                return Err("合并的文本超出 32 MiB".into());
            }
            Ok(Arc::new(Content::text(parts.join(separator))))
        }
        Some(Content::Files { .. }) => {
            let mut result = Vec::new();
            let mut seen = HashSet::new();
            for item in items {
                let Content::Files { paths } = item.as_ref() else {
                    return Err("混合选择无法一次复制或粘贴，请按类型分别选择".into());
                };
                result.extend(paths.iter().filter(|path| seen.insert(*path)).cloned());
            }
            Ok(Arc::new(Content::Files { paths: result }))
        }
        Some(Content::Image { .. }) => Err("复制或粘贴图像时请只选择一张".into()),
        None => Err("请先选择历史条目".into()),
    }
}

pub fn missing_files(paths: &[PathBuf]) -> Vec<&Path> {
    paths
        .iter()
        .filter(|path| !path.try_exists().unwrap_or(false))
        .map(PathBuf::as_path)
        .collect()
}

pub struct Vault {
    path: PathBuf,
    key: Zeroizing<Vec<u8>>,
    pub history: History,
}
impl Vault {
    pub fn open_with_cached_key(
        path: PathBuf,
        key_service: &str,
        cached_key: Option<&Zeroizing<Vec<u8>>>,
    ) -> AppResult<Self> {
        let stored = match fs::read(&path) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return Err("无法读取剪贴板历史文件".into()),
        };
        let key = if let Some(cached) = cached_key {
            cached.clone()
        } else {
            let entry = keyring::Entry::new(key_service, "history-v1")
                .map_err(|_| "无法打开系统凭据库")?;
            match entry.get_secret() {
                Ok(key) => Zeroizing::new(key),
                Err(keyring::Error::NoEntry) if stored.is_none() => {
                    let mut key = Zeroizing::new(vec![0; 32]);
                    OsRng.fill_bytes(&mut key);
                    entry
                        .set_secret(&key)
                        .map_err(|_| "无法保存剪贴板加密密钥")?;
                    key
                }
                Err(_) => return Err("无法取得剪贴板加密密钥，请检查系统凭据库授权".into()),
            }
        };
        let history = match stored {
            Some(bytes) => decode_owned(&key, bytes)?,
            None => History::default(),
        };
        Ok(Self { path, key, history })
    }

    pub fn key(&self) -> &Zeroizing<Vec<u8>> {
        &self.key
    }

    pub fn commit(&mut self, next: History) -> AppResult<()> {
        let bytes = encode(&self.key, &next)?;
        fs::create_dir_all(self.path.parent().ok_or("剪贴板目录无效")?)
            .map_err(|_| "无法创建剪贴板历史目录")?;
        staged_file(&self.path, &bytes)?
            .persist(&self.path)
            .map_err(|_| "无法替换剪贴板历史文件")?;
        self.history = next;
        Ok(())
    }
}

fn encode(key: &[u8], history: &History) -> AppResult<Vec<u8>> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| "剪贴板密钥无效")?;
    let mut nonce = [0; 12];
    OsRng.fill_bytes(&mut nonce);
    let plain = Zeroizing::new(serde_json::to_vec(history).map_err(|_| "无法编码剪贴板历史")?);
    let mut bytes = HEADER.to_vec();
    bytes.extend(nonce);
    bytes.extend(
        cipher
            .encrypt(Nonce::from_slice(&nonce), plain.as_slice())
            .map_err(|_| "无法加密剪贴板历史")?,
    );
    Ok(bytes)
}
fn decode_owned(key: &[u8], stored: Vec<u8>) -> AppResult<History> {
    let plain = {
        let bytes = stored
            .strip_prefix(HEADER)
            .filter(|bytes| bytes.len() >= 28)
            .ok_or("剪贴板历史文件损坏")?;
        let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| "剪贴板密钥无效")?;
        Zeroizing::new(
            cipher
                .decrypt(Nonce::from_slice(&bytes[..12]), &bytes[12..])
                .map_err(|_| "剪贴板历史无法解密")?,
        )
    };
    // 密文缓冲在反序列化 JSON 前立刻释放，降低峰值内存占用。
    drop(stored);
    let history: History = serde_json::from_slice(&plain).map_err(|_| "剪贴板历史格式无效")?;
    history.preferences.validate()?;
    Ok(history)
}
#[cfg(test)]
fn decode(key: &[u8], bytes: &[u8]) -> AppResult<History> {
    decode_owned(key, bytes.to_vec())
}

pub fn image(bytes: Vec<u8>, width: u32, height: u32) -> Content {
    Content::Image {
        png: Arc::from(bytes),
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_retains_star_and_trimming_drops_only_ordinary_entries() {
        let mut history = History::default();
        history.preferences.max_items = 1;
        history.record(Content::text("line 1\r\nline 2".into()), 1);
        history.entries[0].starred = true;
        history.record(Content::text("ordinary".into()), 2);
        history.record(Content::text("line 1\r\nline 2".into()), 3);
        assert_eq!(history.entries[0].time, 3);
        assert!(history.entries[0].starred);
        history.record(Content::text("replacement".into()), 4);
        assert_eq!(history.entries.len(), 2);
        assert!(history.list("text", "ordinary", 0).is_empty());
    }

    #[test]
    fn encrypted_roundtrip_persists_actions_and_content() {
        let mut history = History::default();
        history.preferences.enter = Action::Copy;
        history.record(Content::text("private-text".into()), 1);
        let sealed = encode(&[9; 32], &history).unwrap();
        assert!(!sealed.windows(12).any(|bytes| bytes == b"private-text"));
        assert!(decode(&[8; 32], &sealed).is_err());
        let restored = decode(&[9; 32], &sealed).unwrap();
        assert!(matches!(restored.preferences.enter, Action::Copy));
        assert!(matches!(restored.preferences.double_click, Action::Paste));
        assert_eq!(restored.list("all", "", 0)[0].title, "private-text");
    }

    #[test]
    fn image_binary_storage_preserves_wire_format_and_legacy_digest() {
        let raw_png = b"\x89PNG\r\n\x1a\nfake-png-payload".to_vec();
        let mut history = History::default();
        assert!(history.record(image(raw_png.clone(), 64, 32), 10));
        history.entries[0].starred = true;
        let expected_id = format!(
            "{:x}",
            Sha256::new()
                .chain_update("image")
                .chain_update(STANDARD.encode(&raw_png))
                .finalize()
        );
        assert_eq!(history.entries[0].id, expected_id);

        let sealed = encode(&[5; 32], &history).unwrap();
        let restored = decode(&[5; 32], &sealed).unwrap();
        assert_eq!(restored.entries.len(), 1);
        assert_eq!(restored.entries[0].id, expected_id);
        assert!(restored.entries[0].starred);
        assert!(matches!(
            restored.entries[0].content.as_ref(),
            Content::Image { png, width: 64, height: 32 } if png.as_ref() == raw_png.as_slice()
        ));
    }

    #[test]
    fn selection_keeps_order_and_refuses_lossy_mixed_content() {
        let first = Arc::new(Content::text("one".into()));
        let second = Arc::new(Content::text("two".into()));
        let joined = combine(&[second, first.clone()], "\r\n").unwrap();
        assert!(matches!(joined.as_ref(), Content::Text { text, .. } if text == "two\r\none"));
        assert!(combine(
            &[
                first,
                Arc::new(Content::Files {
                    paths: vec!["a".into()]
                })
            ],
            ""
        )
        .is_err());
    }
}
