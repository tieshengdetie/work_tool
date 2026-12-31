use crate::{changed, models::AppResult, runtime, AppContext};
use base64::{engine::general_purpose::STANDARD, Engine};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering as AtomicOrdering},
        Arc, Mutex,
    },
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

const QUESTION_ENDPOINTS_VERSION: Version = Version::new(1, 1, 0);
const SDK: Version = Version::new(1, 0, 0);
const MAX_PACKAGE: u64 = 24 * 1024 * 1024;
const REMOTE_CATALOG_FILE: &str = "remote-catalog.json";
const DEFAULT_CATALOG_URL: &str = env!("WORKTOOL_PLUGIN_CATALOG_URL");
const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];
const REMOTE_MIRROR_BASES: &[&str] = &[
    "https://testingcf.jsdelivr.net/gh/tieshengdetie/work_tool@plugins-dist",
    "https://gcore.jsdelivr.net/gh/tieshengdetie/work_tool@plugins-dist",
    "https://fastly.jsdelivr.net/gh/tieshengdetie/work_tool@plugins-dist",
    "https://cdn.jsdelivr.net/gh/tieshengdetie/work_tool@plugins-dist",
    "https://github.com/tieshengdetie/work_tool/releases/download/plugins-latest",
];
static PREFERRED_MIRROR_IDX: AtomicUsize = AtomicUsize::new(0);
pub const MAX_INPUT: usize = 1024 * 1024;
struct BundledOfficial {
    manifest: &'static str,
    icon: &'static str,
    digest: [u8; 32],
    size: u64,
    url: &'static str,
    raw: Option<&'static [u8]>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteCatalog {
    schema: u32,
    #[serde(default)]
    updated_at: String,
    plugins: Vec<RemotePluginEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemotePluginEntry {
    id: String,
    manifest: Manifest,
    icon: String,
    #[serde(default)]
    asset_name: Option<String>,
    url: String,
    sha256: String,
    size: u64,
    #[serde(default)]
    compressed_size: Option<u64>,
    target: String,
}

#[derive(Clone)]
struct RemoteSource {
    asset_name: String,
    url: String,
    sha256: String,
    size: u64,
    package: Arc<Package>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DownloadProgress {
    id: String,
    received: u64,
    total: u64,
    percent: u8,
}

const OFFICIAL: &[BundledOfficial] = include!(concat!(env!("OUT_DIR"), "/official.rs"));
pub(crate) const RETIRED_WORKSPACE_CHECK_ID: &str = "workspace-check";

fn check_retired(id: &str) -> AppResult<()> {
    if id == RETIRED_WORKSPACE_CHECK_ID {
        return Err("此插件已停用，无法安装".into());
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: Version,
    minimum_sdk: Version,
    pub description: String,
    pub category: String,
    pub icon: String,
    entry: String,
    style: String,
    pub permissions: BTreeSet<String>,
    pub features: Vec<Feature>,
    #[serde(default, rename = "externalDatabase", skip_serializing)]
    _legacy_external_database: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    worker: Option<WorkerManifest>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkerManifest {
    protocol: u32,
    target: String,
    entry: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feature {
    pub id: String,
    pub name: String,
    pub aliases: Vec<String>,
    pub input: Option<InputRule>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum InputRule {
    JsonContainer {
        #[serde(rename = "maxBytes")]
        max_bytes: usize,
    },
    ImageUrl {
        #[serde(rename = "maxBytes")]
        max_bytes: usize,
    },
    TextPrefix {
        prefix: String,
        #[serde(rename = "maxBytes")]
        max_bytes: usize,
    },
}
impl InputRule {
    fn limit(&self) -> usize {
        match self {
            Self::JsonContainer { max_bytes }
            | Self::ImageUrl { max_bytes }
            | Self::TextPrefix { max_bytes, .. } => *max_bytes,
        }
    }
    pub fn matches(&self, text: &str) -> bool {
        if text.len() > self.limit() {
            return false;
        }
        match self {
            Self::JsonContainer { .. } => {
                // Preserve the original text for the editor, including integers outside JS's safe range.
                let text = text.trim_start_matches('\u{feff}').trim();
                matches!(text.as_bytes().first(), Some(b'{' | b'['))
                    && serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok()
            }
            Self::ImageUrl { .. } => image_url_matches(text),
            Self::TextPrefix { prefix, .. } => text.trim_start().starts_with(prefix),
        }
    }
}

fn url_whitespace(c: char) -> bool {
    // Match JavaScript String.trim() and the whitespace class used by the renderer.
    (c.is_whitespace() && c != '\u{0085}') || c == '\u{feff}'
}

pub(crate) fn trim_image_url(text: &str) -> &str {
    text.trim_matches(url_whitespace)
}

fn image_url_matches(text: &str) -> bool {
    let address = trim_image_url(text);
    let Some((scheme, rest)) = address.split_once("://") else {
        return false;
    };
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        || matches!(rest.as_bytes().first(), None | Some(b'/' | b'?' | b'#'))
        || address.chars().any(|c| url_whitespace(c) || c.is_control() || c == '\\')
    {
        return false;
    }
    let Ok(url) = url::Url::parse(address) else {
        return false;
    };
    url.path()
        .rsplit('/')
        .next()
        .and_then(|segment| segment.rsplit_once('.'))
        .is_some_and(|(_, extension)| {
            ["jpg", "jpeg", "png", "webp", "gif", "bmp", "svg"]
                .iter()
                .any(|allowed| extension.eq_ignore_ascii_case(allowed))
        })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<'a> {
    format: u32,
    #[serde(borrow)]
    files: BTreeMap<Cow<'a, str>, EncodedFile<'a>>,
    #[serde(borrow)]
    signature: Option<Cow<'a, str>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EncodedFile<'a> {
    #[serde(borrow)]
    sha256: Cow<'a, str>,
    #[serde(borrow)]
    data: Cow<'a, str>,
}

enum PayloadSource {
    Bundled(&'static [u8]),
    Remote,
    Release(PathBuf),
    Memory {
        script: Vec<u8>,
        style: Vec<u8>,
        worker: Option<Vec<u8>>,
    },
}

pub struct Package {
    pub manifest: Manifest,
    pub official: bool,
    icon: String,
    pub digest: [u8; 32],
    payload: Mutex<PayloadSource>,
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 48
        && id.as_bytes()[0].is_ascii_lowercase()
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}
fn display_text(value: &str, limit: usize) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= limit
        && !value.chars().any(char::is_control)
}
fn valid_file(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 80
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c))
}
fn validate_manifest(manifest: &Manifest, official: bool) -> AppResult<()> {
    if !valid_id(&manifest.id)
        || !display_text(&manifest.name, 48)
        || !display_text(&manifest.description, 200)
        || !display_text(&manifest.category, 32)
        || manifest.minimum_sdk > SDK
        || manifest.minimum_sdk.major != SDK.major
        || manifest.features.is_empty()
        || manifest.features.len() > 32
        || !manifest.entry.ends_with(".js")
        || !manifest.style.ends_with(".css")
        || !manifest.icon.ends_with(".png")
    {
        return Err("插件清单无效或需要更新 WorkTool".into());
    }
    let mut feature_ids = BTreeSet::new();
    for feature in &manifest.features {
        if !valid_id(&feature.id)
            || !feature_ids.insert(&feature.id)
            || !display_text(&feature.name, 48)
            || feature.aliases.len() > 24
            || feature.aliases.iter().any(|alias| !display_text(alias, 48))
            || feature
                .input
                .as_ref()
                .is_some_and(|rule| rule.limit() == 0 || rule.limit() > MAX_INPUT)
            || matches!(&feature.input, Some(InputRule::TextPrefix { prefix, .. }) if !display_text(prefix, 64))
        {
            return Err("功能入口或输入匹配规则无效".into());
        }
    }
    for permission in &manifest.permissions {
        if !matches!(
            permission.as_str(),
            "storage" | "clipboard.read" | "clipboard.write" | "files.readText"
        ) && !(official
            && matches!(
                permission.as_str(),
                "native.question" | "worker" | "native.authenticator" | "images.remote"
            ))
            && !(official && manifest.id == crate::clipboard::ID && permission == "native.clipboard")
            && !(official && manifest.id == crate::screenshot::ID && permission == crate::screenshot::PERMISSION)
            && !(official && manifest.id == crate::vocab::ID && permission == crate::vocab::PERMISSION)
        {
            return Err(format!("当前来源不能申请权限：{permission}"));
        }
    }
    if let Some(worker) = &manifest.worker {
        if !official || worker.protocol != 1 || worker.target != env!("WORKTOOL_TARGET") {
            return Err("工作进程需要可信签名和当前系统架构".into());
        }
    }
    Ok(())
}

fn load_bundled_metadata(bundled: &BundledOfficial) -> AppResult<Package> {
    let manifest: Manifest = serde_json::from_str(bundled.manifest)
        .map_err(|e| format!("清单字段无效：{e}"))?;
    validate_manifest(&manifest, true)?;
    let payload = match bundled.raw {
        Some(raw) => PayloadSource::Bundled(raw),
        None => PayloadSource::Remote,
    };
    Ok(Package {
        manifest,
        official: true,
        icon: bundled.icon.to_owned(),
        digest: bundled.digest,
        payload: Mutex::new(payload),
    })
}

fn parse_digest_hex(hex: &str) -> AppResult<[u8; 32]> {
    if !valid_digest(hex) {
        return Err("插件摘要格式无效".into());
    }
    let mut out = [0u8; 32];
    for i in 0..32 {
        out[i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)
            .map_err(|_| "插件摘要格式无效")?;
    }
    Ok(out)
}

fn validate_https_url(raw: &str) -> AppResult<url::Url> {
    let parsed = url::Url::parse(raw.trim()).map_err(|_| "远程地址无效")?;
    if parsed.scheme() != "https" {
        return Err("远程插件地址必须使用 HTTPS".into());
    }
    Ok(parsed)
}

fn extract_asset_filename(url: &str, explicit: Option<&str>) -> Option<String> {
    let raw = explicit
        .filter(|s| !s.trim().is_empty())
        .or_else(|| url.trim().rsplit('/').next())?;
    let clean = raw.split('?').next()?.trim();
    let valid = !clean.is_empty()
        && clean.len() <= 160
        && !clean.contains("..")
        && clean
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    valid.then(|| clean.to_owned())
}

fn candidate_catalog_urls() -> Vec<(Option<usize>, String)> {
    if let Ok(custom) = std::env::var("WORKTOOL_PLUGIN_CATALOG_URL") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return vec![(None, trimmed.to_owned())];
        }
    }
    let mut urls: Vec<(Option<usize>, String)> = REMOTE_MIRROR_BASES
        .iter()
        .enumerate()
        .map(|(idx, base)| (Some(idx), format!("{base}/catalog.json")))
        .collect();
    if !urls.iter().any(|(_, u)| u == DEFAULT_CATALOG_URL) {
        urls.push((None, DEFAULT_CATALOG_URL.to_owned()));
    }
    urls
}

fn candidate_asset_urls(source: &RemoteSource) -> Vec<(Option<usize>, String)> {
    let mut out = Vec::new();
    let mut push_unique = |mirror_idx: Option<usize>, candidate: String| {
        if !out.iter().any(|(_, u)| u == &candidate) {
            out.push((mirror_idx, candidate));
        }
    };
    if let Ok(custom_base) = std::env::var("WORKTOOL_PLUGIN_BASE_URL") {
        let trimmed = custom_base.trim().trim_end_matches('/');
        if !trimmed.is_empty() && !source.asset_name.is_empty() {
            push_unique(None, format!("{trimmed}/{}", source.asset_name));
        }
    }
    if !source.asset_name.is_empty() && !REMOTE_MIRROR_BASES.is_empty() {
        let start = PREFERRED_MIRROR_IDX.load(AtomicOrdering::Relaxed) % REMOTE_MIRROR_BASES.len();
        for offset in 0..REMOTE_MIRROR_BASES.len() {
            let idx = (start + offset) % REMOTE_MIRROR_BASES.len();
            push_unique(
                Some(idx),
                format!("{}/{}", REMOTE_MIRROR_BASES[idx], source.asset_name),
            );
        }
    }
    push_unique(None, source.url.clone());
    out
}

fn maybe_decompress_plugin_zstd(bytes: &[u8]) -> AppResult<Vec<u8>> {
    if !bytes.starts_with(&ZSTD_MAGIC) {
        return Ok(bytes.to_vec());
    }
    let decoder = ruzstd::StreamingDecoder::new(Cursor::new(bytes))
        .map_err(|e| format!("Zstd 解压插件包初始化失败：{e}"))?;
    let mut out = Vec::new();
    decoder
        .take(MAX_PACKAGE + 1)
        .read_to_end(&mut out)
        .map_err(|e| format!("Zstd 解压插件包失败：{e}"))?;
    if out.len() as u64 > MAX_PACKAGE {
        return Err("解压后的插件包超过 24 MB 限制".into());
    }
    Ok(out)
}

fn build_remote_source(entry: &RemotePluginEntry) -> AppResult<RemoteSource> {
    if entry.target != "any" && entry.target != env!("WORKTOOL_TARGET") {
        return Err("插件平台不匹配".into());
    }
    if entry.id != entry.manifest.id {
        return Err("远程目录插件 ID 不一致".into());
    }
    if entry.size == 0 || entry.size > MAX_PACKAGE {
        return Err("远程插件体积超出限制".into());
    }
    if let Some(cs) = entry.compressed_size {
        if cs == 0 || cs > MAX_PACKAGE {
            return Err("远程压缩插件体积超出限制".into());
        }
    }
    validate_https_url(&entry.url)?;
    validate_manifest(&entry.manifest, true)?;
    let digest = parse_digest_hex(&entry.sha256)?;
    let asset_name = extract_asset_filename(&entry.url, entry.asset_name.as_deref())
        .unwrap_or_default();
    let display_size = entry.compressed_size.filter(|&s| s > 0).unwrap_or(entry.size);
    let package = Arc::new(Package {
        manifest: entry.manifest.clone(),
        official: true,
        icon: entry.icon.clone(),
        digest,
        payload: Mutex::new(PayloadSource::Remote),
    });
    Ok(RemoteSource {
        asset_name,
        url: entry.url.clone(),
        sha256: entry.sha256.to_ascii_lowercase(),
        size: display_size,
        package,
    })
}

fn decode_envelope_file(envelope: &Envelope<'_>, name: &str) -> AppResult<Vec<u8>> {
    let file = envelope
        .files
        .get(name)
        .ok_or_else(|| format!("缺少插件资源：{name}"))?;
    let bytes = STANDARD
        .decode(file.data.as_ref())
        .map_err(|_| "插件资源编码无效")?;
    if format!("{:x}", Sha256::digest(&bytes)) != file.sha256.as_ref() {
        return Err(format!("插件资源校验失败：{name}"));
    }
    Ok(bytes)
}

fn unpack(raw: &[u8], official: bool) -> AppResult<Package> {
    if raw.len() as u64 > MAX_PACKAGE {
        return Err("插件包超过 24 MB".into());
    }
    let digest: [u8; 32] = Sha256::digest(raw).into();
    let envelope: Envelope = serde_json::from_slice(raw).map_err(|_| "插件包格式无效")?;
    if envelope.format != 1 || !(4..=5).contains(&envelope.files.len()) {
        return Err("插件包格式或文件数量无效".into());
    }
    let official = official
        || OFFICIAL.iter().any(|item| item.digest == digest)
        || trusted_signature(&envelope)?;
    let mut files = BTreeMap::new();
    for (name, file) in envelope.files {
        if !valid_file(&name) {
            return Err("插件包含无效的资源路径".into());
        }
        let bytes = STANDARD
            .decode(file.data.as_ref())
            .map_err(|_| "插件资源编码无效")?;
        if format!("{:x}", Sha256::digest(&bytes)) != file.sha256.as_ref() {
            return Err(format!("插件资源校验失败：{name}"));
        }
        files.insert(name.into_owned(), bytes);
    }
    let manifest: Manifest =
        serde_json::from_slice(&files.remove("manifest.json").ok_or("缺少 manifest.json")?)
            .map_err(|e| format!("清单字段无效：{e}"))?;
    validate_manifest(&manifest, official)?;
    let script = files.remove(&manifest.entry).ok_or("缺少脚本入口")?;
    let style = files.remove(&manifest.style).ok_or("缺少样式文件")?;
    let icon = files.remove(&manifest.icon).ok_or("缺少插件图标")?;
    if script.is_empty()
        || std::str::from_utf8(&script).is_err()
        || std::str::from_utf8(&style).is_err()
        || icon.len() > 64 * 1024
        || icon.len() < 24
        || !icon.starts_with(b"\x89PNG\r\n\x1a\n")
        || icon[12..16] != *b"IHDR"
        || [16, 20]
            .iter()
            .any(|&i| !(1..=512).contains(&u32::from_be_bytes(icon[i..i + 4].try_into().unwrap())))
        || image::load_from_memory_with_format(&icon, image::ImageFormat::Png).is_err()
    {
        return Err("插件脚本、样式或 PNG 图标无效".into());
    }
    let worker = if let Some(worker) = &manifest.worker {
        let bytes = files.remove(&worker.entry).ok_or("缺少平台工作进程")?;
        if bytes.is_empty() {
            return Err("平台工作进程为空".into());
        }
        Some(bytes)
    } else {
        None
    };
    if !files.is_empty() {
        return Err("插件包包含未声明的资源".into());
    }
    Ok(Package {
        manifest,
        official,
        icon: format!("data:image/png;base64,{}", STANDARD.encode(icon)),
        digest,
        payload: Mutex::new(PayloadSource::Memory {
            script,
            style,
            worker,
        }),
    })
}

fn trusted_signature(envelope: &Envelope<'_>) -> AppResult<bool> {
    let Some(signature) = &envelope.signature else {
        return Ok(false);
    };
    let Some(key) = option_env!("WORKTOOL_PLUGIN_SIGNING_PUBLIC_KEY") else {
        return Err("本机宿主未配置插件签名公钥".into());
    };
    let public_key = STANDARD.decode(key).map_err(|_| "插件签名公钥格式无效")?;
    let signature = STANDARD
        .decode(signature.as_ref())
        .map_err(|_| "插件签名格式无效")?;
    let mut message = "worktool-plugin-v1\n".to_owned();
    for (name, file) in &envelope.files {
        if !valid_file(name) || !valid_digest(&file.sha256) {
            return Err("签名资源名称或摘要无效".into());
        }
        message.push_str(&format!("{name} {}\n", file.sha256));
    }
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, public_key)
        .verify(message.as_bytes(), &signature)
        .map_err(|_| "插件签名验证失败")?;
    Ok(true)
}

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    release: String,
    enabled: bool,
    #[serde(default)]
    official: bool,
}
#[derive(Default, Clone, Serialize, Deserialize)]
struct Index {
    entries: BTreeMap<String, Entry>,
}
struct Installed {
    index: Index,
    packages: BTreeMap<String, Arc<Package>>,
}
pub struct Registry {
    dir: PathBuf,
    official: BTreeMap<String, Arc<Package>>,
    remote_sources: Mutex<BTreeMap<String, RemoteSource>>,
    installed: Mutex<Installed>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    manifest: Manifest,
    icon_url: String,
    source: &'static str,
    installed: bool,
    enabled: bool,
    catalog_version: Option<Version>,
    running: usize,
    size_bytes: Option<u64>,
    remote_available: bool,
}
impl Package {
    pub fn icon_url(&self) -> String {
        self.icon.clone()
    }
    pub fn has_worker(&self) -> bool {
        self.manifest.worker.is_some()
    }
    fn is_bundled(&self) -> bool {
        matches!(*self.payload.lock().unwrap(), PayloadSource::Bundled(_))
    }
    fn bind_release(&self, path: PathBuf) {
        *self.payload.lock().unwrap() = PayloadSource::Release(path);
    }
    fn load_raw_envelope<'a>(&self, raw: &'a [u8]) -> AppResult<Envelope<'a>> {
        if <[u8; 32]>::from(Sha256::digest(raw)) != self.digest {
            return Err("插件包摘要校验失败".into());
        }
        serde_json::from_slice(raw).map_err(|_| "插件包格式无效".into())
    }
    pub fn web_assets(&self) -> AppResult<(String, String)> {
        let guard = self.payload.lock().unwrap();
        let (script, style) = match &*guard {
            PayloadSource::Memory { script, style, .. } => (script.clone(), style.clone()),
            PayloadSource::Bundled(raw) => {
                let envelope = self.load_raw_envelope(raw)?;
                (
                    decode_envelope_file(&envelope, &self.manifest.entry)?,
                    decode_envelope_file(&envelope, &self.manifest.style)?,
                )
            }
            PayloadSource::Remote => return Err("插件尚未下载，请先在插件中心安装".into()),
            PayloadSource::Release(path) => {
                let raw = read_raw(path)?;
                let envelope = self.load_raw_envelope(&raw)?;
                (
                    decode_envelope_file(&envelope, &self.manifest.entry)?,
                    decode_envelope_file(&envelope, &self.manifest.style)?,
                )
            }
        };
        let script = String::from_utf8(script).map_err(|_| "插件脚本编码无效")?;
        let style = String::from_utf8(style).map_err(|_| "插件样式编码无效")?;
        Ok((script, style))
    }
    pub fn worker_binary(&self) -> AppResult<Vec<u8>> {
        if !self.official {
            return Err("缺少已验证的工作进程".into());
        }
        let worker = self
            .manifest
            .worker
            .as_ref()
            .ok_or("缺少已验证的工作进程")?;
        let guard = self.payload.lock().unwrap();
        let bytes = match &*guard {
            PayloadSource::Memory { worker, .. } => {
                worker.clone().ok_or("缺少已验证的工作进程")?
            }
            PayloadSource::Bundled(raw) => {
                let envelope = self.load_raw_envelope(raw)?;
                decode_envelope_file(&envelope, &worker.entry)?
            }
            PayloadSource::Remote => return Err("插件尚未下载，请先在插件中心安装".into()),
            PayloadSource::Release(path) => {
                let raw = read_raw(path)?;
                let envelope = self.load_raw_envelope(&raw)?;
                decode_envelope_file(&envelope, &worker.entry)?
            }
        };
        if bytes.is_empty() {
            return Err("平台工作进程为空".into());
        }
        Ok(bytes)
    }
    fn listing(
        &self,
        installed: bool,
        enabled: bool,
        catalog_version: Option<Version>,
        running: usize,
        size_bytes: Option<u64>,
        remote_available: bool,
    ) -> Listing {
        Listing {
            manifest: self.manifest.clone(),
            icon_url: self.icon.clone(),
            source: if self.official { "official" } else { "local" },
            installed,
            enabled,
            catalog_version,
            running,
            size_bytes,
            remote_available,
        }
    }
}
impl Registry {
    pub fn open(config: &Path) -> AppResult<Self> {
        let dir = config.join("plugin-registry");
        fs::create_dir_all(dir.join("releases")).map_err(|e| e.to_string())?;
        let mut official = BTreeMap::new();
        let mut remote_sources = BTreeMap::new();
        for bundled in OFFICIAL {
            let pkg = Arc::new(load_bundled_metadata(bundled)?);
            if pkg.manifest.id == RETIRED_WORKSPACE_CHECK_ID {
                continue;
            }
            let id = pkg.manifest.id.clone();
            if bundled.raw.is_none() {
                remote_sources.insert(
                    id.clone(),
                    RemoteSource {
                        asset_name: extract_asset_filename(bundled.url, None).unwrap_or_default(),
                        url: bundled.url.to_owned(),
                        sha256: format_digest(&bundled.digest),
                        size: bundled.size,
                        package: pkg.clone(),
                    },
                );
            }
            if official.insert(id, pkg).is_some() {
                return Err("官方目录存在重复插件 ID".into());
            }
        }
        // 加载上次缓存的远程目录（如存在且合法，优先于构建期兜底元数据）
        if let Ok(bytes) = fs::read(dir.join(REMOTE_CATALOG_FILE)) {
            if let Ok(remote) = serde_json::from_slice::<RemoteCatalog>(&bytes) {
                if remote.schema == 1 {
                    for entry in &remote.plugins {
                        if entry.id == RETIRED_WORKSPACE_CHECK_ID {
                            continue;
                        }
                        if let Ok(source) = build_remote_source(entry) {
                            remote_sources.insert(entry.id.clone(), source);
                        }
                    }
                }
            }
        }
        let path = dir.join("index.json");
        let mut index = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice::<Index>(&bytes).map_err(|_| "插件注册表损坏")?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let mut index = Index::default();
                let upgrading = config.join("worktool-config.json").is_file()
                    || config.join("authenticator-vault.enc").is_file();
                for (id, pkg) in official
                    .iter()
                    .filter(|(id, pkg)| pkg.is_bundled() && (upgrading || id.as_str() == "json-tools"))
                {
                    let _ = pkg;
                    index.entries.insert(
                        id.clone(),
                        Entry {
                            release: "bundled".into(),
                            enabled: true,
                            official: true,
                        },
                    );
                }
                atomic_write(
                    &path,
                    &serde_json::to_vec(&index).map_err(|e| e.to_string())?,
                )?;
                index
            }
            Err(error) => return Err(error.to_string()),
        };
        if let Some(entry) = index.entries.remove(RETIRED_WORKSPACE_CHECK_ID) {
            atomic_write(
                &path,
                &serde_json::to_vec(&index).map_err(|e| e.to_string())?,
            )?;
            remove_release(&dir, &entry);
        }
        let mut packages = BTreeMap::new();
        let mut superseded = None;
        for (id, entry) in &mut index.entries {
            if entry.release == "bundled" {
                if let Some(package) = official.get(id).filter(|p| p.is_bundled()) {
                    packages.insert(id.clone(), package.clone());
                }
                continue;
            }
            let is_known_official_release = entry.official
                || official.contains_key(id)
                || remote_sources.contains_key(id)
                || OFFICIAL
                    .iter()
                    .any(|item| format_digest(&item.digest) == entry.release);
            let package = valid_digest(&entry.release)
                .then(|| {
                    let file = dir
                        .join("releases")
                        .join(format!("{}.wtplugin", entry.release));
                    read_package(&file, is_known_official_release)
                        .ok()
                        .filter(|package| {
                            package.manifest.id == *id
                                && format_digest(&package.digest) == entry.release
                                && (!official.contains_key(id) || package.official)
                        })
                })
                .flatten();
            if id == crate::models::QUESTION_PLUGIN_ID
                && package
                    .as_ref()
                    .is_none_or(|package| package.manifest.version < QUESTION_ENDPOINTS_VERSION)
            {
                if let Some(package) = official.get(id).filter(|p| p.is_bundled()) {
                    superseded = Some(entry.clone());
                    entry.release = "bundled".into();
                    packages.insert(id.clone(), package.clone());
                }
            } else if let Some(package) = package {
                packages.insert(id.clone(), Arc::new(package));
            }
        }
        if let Some(previous) = superseded {
            atomic_write(
                &path,
                &serde_json::to_vec(&index).map_err(|e| e.to_string())?,
            )?;
            remove_release(&dir, &previous);
        }
        Ok(Self {
            dir,
            official,
            remote_sources: Mutex::new(remote_sources),
            installed: Mutex::new(Installed { index, packages }),
        })
    }
    pub fn installed(&self, id: &str) -> Option<Arc<Package>> {
        let installed = self.installed.lock().unwrap();
        installed
            .index
            .entries
            .get(id)
            .filter(|entry| entry.enabled)?;
        installed.packages.get(id).cloned()
    }
    pub fn catalog(&self, running: impl Fn(&str) -> usize) -> Vec<Listing> {
        let remote_sources = self.remote_sources.lock().unwrap();
        let installed = self.installed.lock().unwrap();
        let keys: BTreeSet<_> = self
            .official
            .keys()
            .chain(remote_sources.keys())
            .chain(installed.packages.keys())
            .collect();
        keys.into_iter()
            .filter_map(|id| {
                let active = installed.packages.get(id);
                let remote = remote_sources.get(id);
                let official = self.official.get(id);
                let catalog_pkg = remote.map(|r| &r.package).or(official);
                let package = active.or(catalog_pkg)?;
                let size_bytes = remote.map(|r| r.size);
                let remote_available = remote.is_some();
                Some(package.listing(
                    active.is_some(),
                    active.is_some()
                        && installed
                            .index
                            .entries
                            .get(id)
                            .is_some_and(|entry| entry.enabled),
                    catalog_pkg
                        .filter(|pkg| {
                            active.is_none_or(|current| {
                                pkg.manifest.version >= current.manifest.version
                            })
                        })
                        .map(|pkg| pkg.manifest.version.clone()),
                    running(id),
                    size_bytes,
                    remote_available,
                ))
            })
            .collect()
    }
    fn commit(&self, installed: &mut Installed, next: Index) -> AppResult<()> {
        atomic_write(
            &self.dir.join("index.json"),
            &serde_json::to_vec(&next).map_err(|e| e.to_string())?,
        )?;
        installed.index = next;
        Ok(())
    }
    fn install(&self, package: Arc<Package>, raw: Option<&[u8]>) -> AppResult<()> {
        let id = &package.manifest.id;
        check_retired(id)?;
        if id == crate::models::QUESTION_PLUGIN_ID
            && package.manifest.version < QUESTION_ENDPOINTS_VERSION
        {
            return Err("请安装支持分环境接口地址的题目数据查询版本".into());
        }
        if (self.official.contains_key(id)
            || self.remote_sources.lock().unwrap().contains_key(id))
            && !package.official
        {
            return Err("官方插件 ID 由随应用发布的目录保留".into());
        }
        let mut installed = self.installed.lock().unwrap();
        if let Some(old) = installed.packages.get(id) {
            if old.official != package.official {
                return Err("插件来源不能通过更新改变".into());
            }
            if package.manifest.version <= old.manifest.version {
                return Err("已安装同版或更高版本".into());
            }
        }
        let release = if let Some(raw) = raw {
            let digest = format_digest(&package.digest);
            let release_path = self.dir.join("releases").join(format!("{digest}.wtplugin"));
            atomic_write(&release_path, raw)?;
            package.bind_release(release_path);
            digest
        } else {
            "bundled".into()
        };
        let enabled = installed
            .index
            .entries
            .get(id)
            .is_none_or(|entry| entry.enabled);
        let mut next = installed.index.clone();
        let previous = next.entries.insert(
            id.clone(),
            Entry {
                release,
                enabled,
                official: package.official,
            },
        );
        self.commit(&mut installed, next)?;
        installed.packages.insert(id.clone(), package.clone());
        if let Some(entry) =
            previous.filter(|entry| installed.index.entries[id].release != entry.release)
        {
            remove_release(&self.dir, &entry);
        }
        Ok(())
    }
    fn toggle(&self, id: &str, enabled: Option<bool>) -> AppResult<()> {
        let mut installed = self.installed.lock().unwrap();
        let mut next = installed.index.clone();
        let entry = next.entries.get_mut(id).ok_or("插件未安装")?;
        if let Some(enabled) = enabled {
            entry.enabled = enabled;
            self.commit(&mut installed, next)?;
        } else {
            let previous = next.entries.remove(id).unwrap();
            self.commit(&mut installed, next)?;
            installed.packages.remove(id);
            remove_release(&self.dir, &previous);
        }
        Ok(())
    }
}
fn remove_release(dir: &Path, entry: &Entry) {
    if valid_digest(&entry.release) {
        let _ = fs::remove_file(
            dir.join("releases")
                .join(format!("{}.wtplugin", entry.release)),
        );
    }
}
fn valid_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}
fn format_digest(value: &[u8]) -> String {
    value.iter().map(|b| format!("{b:02x}")).collect()
}
fn read_raw(path: &Path) -> AppResult<Vec<u8>> {
    if path.extension().is_none_or(|ext| ext != "wtplugin") {
        return Err("请选择 .wtplugin 文件".into());
    }
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_PACKAGE + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}
fn read_package(path: &Path, official: bool) -> AppResult<Package> {
    let package = unpack(&read_raw(path)?, official)?;
    package.bind_release(path.to_path_buf());
    Ok(package)
}
fn atomic_write(path: &Path, data: &[u8]) -> AppResult<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().ok_or("无效的存储位置")?)
        .map_err(|e| e.to_string())?;
    tmp.write_all(data)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    tmp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn plugin_catalog(
    window: WebviewWindow,
    registry: State<'_, Registry>,
    runtimes: State<'_, runtime::Runtimes>,
) -> AppResult<Vec<Listing>> {
    if !matches!(window.label(), "main" | "launcher") {
        return Err("请在管理中心查看插件".into());
    }
    Ok(registry.catalog(|id| runtimes.count(id)))
}
#[tauri::command]
pub async fn plugin_inspect(window: WebviewWindow) -> AppResult<Option<(String, Listing, String)>> {
    crate::commands::settings_only(&window)?;
    let path = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .add_filter("WorkTool 插件", &["wtplugin"])
        .pick_file()
        .await;
    let Some(path) = path else {
        return Ok(None);
    };
    let path = path.path().to_owned();
    tauri::async_runtime::spawn_blocking(move || {
        let package = read_package(&path, false)?;
        check_retired(&package.manifest.id)?;
        Ok(Some((
            path.to_string_lossy().into_owned(),
            package.listing(false, false, None, 0, None, false),
            format_digest(&package.digest),
        )))
    })
    .await
    .map_err(|_| "无法读取插件文件")?
}
fn shared_http_client() -> AppResult<&'static reqwest::Client> {
    use std::sync::OnceLock;
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    if let Some(client) = CLIENT.get() {
        return Ok(client);
    }
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(120))
        .user_agent("WorkTool-Desktop")
        .build()
        .map_err(|e| format!("初始化网络客户端失败：{e}"))?;
    let _ = CLIENT.set(client);
    Ok(CLIENT.get().expect("client initialized"))
}

async fn download_from_single_url(
    app: &AppHandle,
    id: &str,
    raw_url: &str,
    expected_size: u64,
    connect_timeout_secs: u64,
) -> AppResult<Vec<u8>> {
    let url = validate_https_url(raw_url)?;
    let client = shared_http_client()?;
    let mut response = tokio::time::timeout(
        Duration::from_secs(connect_timeout_secs),
        client.get(url).send(),
    )
    .await
    .map_err(|_| "连接镜像节点超时".to_owned())?
    .map_err(|e| format!("下载请求失败：{e}"))?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status().as_u16()));
    }
    let total = response.content_length().unwrap_or(expected_size);
    if total > MAX_PACKAGE {
        return Err("远程插件包超过 24 MB 限制".into());
    }
    let mut buf = Vec::with_capacity(total.min(MAX_PACKAGE) as usize);
    let mut last_emitted = 0usize;
    while let Some(chunk) = tokio::time::timeout(Duration::from_secs(20), response.chunk())
        .await
        .map_err(|_| "读取下载流超时".to_owned())?
        .map_err(|e| format!("读取插件下载流失败：{e}"))?
    {
        if buf.len() as u64 + chunk.len() as u64 > MAX_PACKAGE {
            return Err("远程插件包超过 24 MB 限制".into());
        }
        buf.extend_from_slice(&chunk);
        if buf.len().saturating_sub(last_emitted) >= 32 * 1024 || buf.len() as u64 >= total {
            last_emitted = buf.len();
            let percent = if total > 0 {
                ((buf.len() as u64 * 100) / total).min(100) as u8
            } else {
                0
            };
            let _ = app.emit(
                "plugin:download-progress",
                DownloadProgress {
                    id: id.to_owned(),
                    received: buf.len() as u64,
                    total,
                    percent,
                },
            );
        }
    }
    maybe_decompress_plugin_zstd(&buf)
}

async fn download_remote_package(
    app: &AppHandle,
    id: &str,
    source: &RemoteSource,
) -> AppResult<(Vec<u8>, String)> {
    let candidates = candidate_asset_urls(source);
    let total_candidates = candidates.len();
    let mut last_err = String::from("没有可用的远程下载源");
    for (i, (mirror_idx, candidate_url)) in candidates.into_iter().enumerate() {
        let is_last = i + 1 == total_candidates;
        let header_timeout = if is_last { 20 } else { 6 };
        match download_from_single_url(app, id, &candidate_url, source.size, header_timeout).await {
            Ok(decompressed) => {
                if let Some(idx) = mirror_idx {
                    PREFERRED_MIRROR_IDX.store(idx, AtomicOrdering::Relaxed);
                }
                let actual_digest = format_digest(&Sha256::digest(&decompressed));
                return Ok((decompressed, actual_digest));
            }
            Err(err) => {
                last_err = err;
            }
        }
    }
    Err(format!(
        "远程插件下载失败（已尝试 CDN 与 GitHub 源）：{last_err}"
    ))
}

async fn fetch_fastest_catalog() -> AppResult<(Vec<u8>, RemoteCatalog)> {
    let client = shared_http_client()?.clone();
    let candidates = candidate_catalog_urls();
    let mut set = tokio::task::JoinSet::new();
    for (mirror_idx, raw_url) in candidates {
        let Ok(parsed_url) = validate_https_url(&raw_url) else {
            continue;
        };
        let c = client.clone();
        set.spawn(async move {
            let resp = c
                .get(parsed_url)
                .timeout(Duration::from_secs(12))
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("HTTP {}", resp.status().as_u16()));
            }
            let bytes = resp.bytes().await.map_err(|e| e.to_string())?.to_vec();
            let catalog: RemoteCatalog =
                serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            if catalog.schema != 1 {
                return Err("不支持的远程插件目录版本".into());
            }
            Ok::<_, String>((mirror_idx, bytes, catalog))
        });
    }
    let mut last_err = String::from("没有可用的目录镜像地址");
    while let Some(joined) = set.join_next().await {
        match joined {
            Ok(Ok((mirror_idx, bytes, catalog))) => {
                if let Some(idx) = mirror_idx {
                    PREFERRED_MIRROR_IDX.store(idx, AtomicOrdering::Relaxed);
                }
                // 首个有效目录胜出，Drop JoinSet 时自动取消其余慢节点请求
                set.abort_all();
                return Ok((bytes, catalog));
            }
            Ok(Err(e)) => last_err = e,
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(format!("获取远程插件目录失败：{last_err}"))
}

async fn refresh_remote_catalog(app: &AppHandle, registry: &Registry) -> AppResult<usize> {
    let (bytes, catalog) = fetch_fastest_catalog().await?;
    let mut updated = Vec::new();
    for entry in &catalog.plugins {
        if entry.id == RETIRED_WORKSPACE_CHECK_ID {
            continue;
        }
        if let Ok(source) = build_remote_source(entry) {
            updated.push((entry.id.clone(), source));
        }
    }
    let count = updated.len();
    atomic_write(&registry.dir.join(REMOTE_CATALOG_FILE), &bytes)?;
    {
        let mut guard = registry.remote_sources.lock().unwrap();
        for (id, source) in updated {
            guard.insert(id, source);
        }
    }
    changed(app);
    Ok(count)
}

#[tauri::command]
pub async fn plugin_refresh_catalog(
    app: AppHandle,
    window: WebviewWindow,
    registry: State<'_, Registry>,
) -> AppResult<usize> {
    crate::commands::settings_only(&window)?;
    refresh_remote_catalog(&app, &registry).await
}

fn download_cache_path(dir: &Path, id: &str, sha256: &str) -> PathBuf {
    dir.join("downloads").join(format!("{id}-{sha256}.wtplugin"))
}

fn read_cached_package(dir: &Path, id: &str, expected_sha256: &str) -> Option<Vec<u8>> {
    if !valid_id(id) || !valid_digest(expected_sha256) {
        return None;
    }
    let path = download_cache_path(dir, id, expected_sha256);
    let raw = fs::read(&path).ok()?;
    if raw.len() as u64 > MAX_PACKAGE {
        let _ = fs::remove_file(&path);
        return None;
    }
    if format_digest(&Sha256::digest(&raw)) == expected_sha256 {
        Some(raw)
    } else {
        let _ = fs::remove_file(&path);
        None
    }
}

fn write_download_cache(dir: &Path, id: &str, sha256: &str, raw: &[u8]) {
    if !valid_id(id) || !valid_digest(sha256) {
        return;
    }
    let cache_dir = dir.join("downloads");
    if fs::create_dir_all(&cache_dir).is_ok() {
        let _ = atomic_write(&download_cache_path(dir, id, sha256), raw);
    }
}

#[tauri::command]
pub async fn plugin_install(
    app: AppHandle,
    window: WebviewWindow,
    registry: State<'_, Registry>,
    id: String,
    path: Option<String>,
    digest: Option<String>,
) -> AppResult<()> {
    crate::commands::settings_only(&window)?;
    let runtimes = app.state::<runtime::Runtimes>();
    let _guard = runtimes.prevent_mutation(&id).await?;
    if let Some(path) = path {
        let raw = read_raw(Path::new(&path))?;
        let package = Arc::new(unpack(&raw, false)?);
        if digest.as_deref() != Some(format_digest(&package.digest).as_str()) {
            return Err("插件包已变化，请重新选择并检查权限".into());
        }
        if package.manifest.id != id {
            return Err("插件 ID 与待安装插件不符".into());
        }
        registry.install(package, Some(&raw))?;
    } else if let Some(package) = registry.official.get(&id).filter(|p| p.is_bundled()).cloned() {
        registry.install(package, None)?;
    } else {
        // 首次远程安装前自动同步一次最新 catalog.json，避免使用构建期内嵌的旧摘要
        if !registry.dir.join(REMOTE_CATALOG_FILE).is_file() {
            let _ = refresh_remote_catalog(&app, &registry).await;
        }
        let remote = registry
            .remote_sources
            .lock()
            .unwrap()
            .get(&id)
            .cloned()
            .ok_or("目录中没有此插件，请先点击「检查更新」")?;

        // 优先命中本地已下载且摘要匹配的缓存包，避免安装失败后重试重复下载
        let (raw, actual_digest, expected_sha) =
            if let Some(cached) = read_cached_package(&registry.dir, &id, &remote.sha256) {
                (cached, remote.sha256.clone(), remote.sha256.clone())
            } else {
                let (downloaded, actual) = download_remote_package(&app, &id, &remote).await?;
                // 先按实际摘要落盘缓存，后续若解包/安装失败可直接复用
                write_download_cache(&registry.dir, &id, &actual, &downloaded);
                if actual != remote.sha256 {
                    let _ = refresh_remote_catalog(&app, &registry).await;
                    let refreshed = registry.remote_sources.lock().unwrap().get(&id).cloned();
                    match refreshed.filter(|src| src.sha256 == actual) {
                        Some(src) => (downloaded, actual, src.sha256),
                        None => {
                            let _ = fs::remove_file(download_cache_path(&registry.dir, &id, &actual));
                            return Err("远程插件包 SHA-256 校验失败，请点击「检查更新」后重试".into());
                        }
                    }
                } else {
                    (downloaded, actual, remote.sha256.clone())
                }
            };

        let cache_file = download_cache_path(&registry.dir, &id, &actual_digest);
        let package = match unpack(&raw, true) {
            Ok(pkg) => Arc::new(pkg),
            Err(err) => {
                // 若包格式本身损坏，清理坏缓存避免重试卡死
                if err.contains("格式") || err.contains("摘要") || err.contains("校验") {
                    let _ = fs::remove_file(&cache_file);
                }
                return Err(err);
            }
        };
        if package.manifest.id != id {
            let _ = fs::remove_file(&cache_file);
            return Err("远程插件 ID 与待安装插件不符".into());
        }
        registry.install(package, Some(&raw))?;
        // 安装成功后 releases/<sha256>.wtplugin 已落盘，清理下载缓存避免重复占空间
        if actual_digest == expected_sha {
            let _ = fs::remove_file(&cache_file);
        }
    }
    if id == crate::clipboard::ID {
        crate::clipboard::installation_changed(&app).await;
    }
    if id == crate::screenshot::ID {
        crate::screenshot::installation_changed(&app).await;
    }
    changed(&app);
    Ok(())
}
#[tauri::command]
pub async fn plugin_manage(
    app: AppHandle,
    window: WebviewWindow,
    registry: State<'_, Registry>,
    id: String,
    action: String,
) -> AppResult<()> {
    crate::commands::settings_only(&window)?;
    let runtimes = app.state::<runtime::Runtimes>();
    let _guard = runtimes.prevent_mutation(&id).await?;
    match action.as_str() {
        "enable" => registry.toggle(&id, Some(true))?,
        "disable" => registry.toggle(&id, Some(false))?,
        "uninstall" => registry.toggle(&id, None)?,
        _ => return Err("未知的插件操作".into()),
    }
    if id == crate::clipboard::ID {
        crate::clipboard::installation_changed(&app).await;
    }
    if id == crate::screenshot::ID {
        crate::screenshot::installation_changed(&app).await;
    }
    changed(&app);
    Ok(())
}
#[tauri::command]
pub async fn plugin_clear_data(
    app: AppHandle,
    window: WebviewWindow,
    context: State<'_, AppContext>,
    id: String,
) -> AppResult<()> {
    crate::commands::settings_only(&window)?;
    if !valid_id(&id) {
        return Err("插件 ID 无效".into());
    }
    if id == "authenticator" {
        return Err("保险库数据请在身份验证器内管理".into());
    }
    let runtimes = app.state::<runtime::Runtimes>();
    let _runtime_guard = runtimes.prevent_mutation(&id).await?;
    let _guard = context.mutation.lock().await;
    if id == crate::clipboard::ID {
        return crate::clipboard::clear_data(&app);
    }
    if id == crate::vocab::ID {
        app.state::<crate::vocab::Service>().clear_all_data()?;
    }
    context.local.lock().await.clear_plugin_data(&id)?;
    changed(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn build_package(id: &str, version: &str, permissions: &[&str]) -> Value {
        let builtin = OFFICIAL
            .iter()
            .find(|item| load_bundled_metadata(item).unwrap().manifest.id == "json-tools")
            .unwrap()
            .raw
            .unwrap();
        let mut package: Value = serde_json::from_slice(builtin).unwrap();
        package.as_object_mut().unwrap().remove("signature");
        let manifest = &mut package["files"]["manifest.json"];
        let mut content: Value =
            serde_json::from_slice(&STANDARD.decode(manifest["data"].as_str().unwrap()).unwrap())
                .unwrap();
        content["id"] = json!(id);
        content["version"] = json!(version);
        content["permissions"] = json!(permissions);
        let data = serde_json::to_vec(&content).unwrap();
        *manifest = json!({"data": STANDARD.encode(&data), "sha256": format!("{:x}", Sha256::digest(&data))});
        package
    }
    fn local(pkg: &Value) -> (Vec<u8>, Arc<Package>) {
        let raw = serde_json::to_vec(pkg).unwrap();
        let parsed = Arc::new(unpack(&raw, false).unwrap());
        (raw, parsed)
    }
    #[test]
    fn local_package_install_upgrade_disable_and_uninstall_preserve_identity() {
        let directory = tempfile::tempdir().unwrap();
        let registry = Registry::open(directory.path()).unwrap();
        let id = "registry-example";
        assert!(registry.installed(id).is_none());
        let (raw, package) = local(&build_package(id, "1.0.0", &["storage"]));
        registry.install(package, Some(&raw)).unwrap();
        let (raw, package) = local(&build_package(id, "0.9.0", &["storage"]));
        assert!(registry.install(package, Some(&raw)).is_err());
        assert_eq!(
            registry.installed(id).unwrap().manifest.version,
            Version::new(1, 0, 0)
        );
        let (raw, package) = local(&build_package(id, "1.1.0", &["storage"]));
        registry.install(package, Some(&raw)).unwrap();
        let (script, _) = registry.installed(id).unwrap().web_assets().unwrap();
        assert!(!script.is_empty());
        registry.toggle(id, Some(false)).unwrap();
        let registry = Registry::open(directory.path()).unwrap();
        assert!(registry.installed(id).is_none());
        registry.toggle(id, Some(true)).unwrap();
        assert_eq!(
            registry.installed(id).unwrap().manifest.version,
            Version::new(1, 1, 0)
        );
        registry.toggle(id, None).unwrap();
        assert!(Registry::open(directory.path())
            .unwrap()
            .installed(id)
            .is_none());
    }
    #[test]
    fn bad_checksum_path_authority_and_official_impersonation_are_rejected() {
        let directory = tempfile::tempdir().unwrap();
        let registry = Registry::open(directory.path()).unwrap();
        let mut package = build_package("json-tools", "2.0.0", &["storage"]);
        let (raw, spoof) = local(&package);
        assert!(registry.install(spoof, Some(&raw)).is_err());
        package["files"]["app.js"]["sha256"] = json!("invalid");
        assert!(unpack(&serde_json::to_vec(&package).unwrap(), false).is_err());
        let mut package = build_package("new-notes", "2.0.0", &["storage"]);
        let files = package["files"].as_object_mut().unwrap();
        let script = files.remove("app.js").unwrap();
        files.insert("../app.js".into(), script);
        assert!(unpack(&serde_json::to_vec(&package).unwrap(), false).is_err());
        let native = build_package("new-notes", "1.0.0", &["native.question"]);
        assert!(unpack(&serde_json::to_vec(&native).unwrap(), false).is_err());
        assert!(registry.installed("json-tools").is_some());
    }
    #[test]
    fn upgrades_keep_original_plugin_ids_and_do_not_reinstall_removed_plugins() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join("worktool-config.json"), b"{}").unwrap();
        let registry = Registry::open(directory.path()).unwrap();
        assert!(registry
            .official
            .iter()
            .filter(|(_, pkg)| pkg.is_bundled())
            .all(|(id, _)| registry.installed(id).is_some()));
        let catalog = registry.catalog(|_| 0);
        assert!(catalog
            .iter()
            .filter(|item| item.manifest.id != "json-tools")
            .all(|item| item.remote_available));
        registry.toggle("json-tools", None).unwrap();
        assert!(Registry::open(directory.path())
            .unwrap()
            .installed("json-tools")
            .is_none());
    }

    #[test]
    fn remote_catalog_validates_https_platform_and_digest() {
        let raw_pkg = serde_json::to_vec(&build_package("remote-demo", "1.0.0", &["storage"])).unwrap();
        let parsed = unpack(&raw_pkg, true).unwrap();
        let sha256 = format_digest(&parsed.digest);
        let ok_entry = RemotePluginEntry {
            id: "remote-demo".into(),
            manifest: parsed.manifest.clone(),
            icon: parsed.icon.clone(),
            asset_name: Some("remote-demo-1.0.0-12345678.wtplugin.zst".into()),
            url: "https://github.com/tieshengdetie/work_tool/releases/download/plugins-latest/remote-demo-1.0.0-12345678.wtplugin.zst".into(),
            sha256: sha256.clone(),
            size: raw_pkg.len() as u64,
            compressed_size: Some(1024),
            target: "any".into(),
        };
        let built_src = build_remote_source(&ok_entry).unwrap();
        assert_eq!(built_src.size, 1024);
        assert_eq!(built_src.asset_name, "remote-demo-1.0.0-12345678.wtplugin.zst");
        let candidates = candidate_asset_urls(&built_src);
        assert!(candidates.len() >= REMOTE_MIRROR_BASES.len());
        assert!(candidates.iter().any(|(_, u)| u.contains("testingcf.jsdelivr.net")));
        assert!(candidates.iter().any(|(_, u)| u.contains("github.com")));
        assert_eq!(maybe_decompress_plugin_zstd(&raw_pkg).unwrap(), raw_pkg);

        let mut http_entry = ok_entry.clone();
        http_entry.url = "http://example.com/a.wtplugin".into();
        assert!(build_remote_source(&http_entry).is_err());

        let mut bad_target = ok_entry.clone();
        bad_target.target = "unknown-os-arch".into();
        assert!(build_remote_source(&bad_target).is_err());

        let mut bad_sha = ok_entry;
        bad_sha.sha256 = "not-a-sha".into();
        assert!(build_remote_source(&bad_sha).is_err());
    }

    #[test]
    fn download_cache_reuses_valid_package_and_clears_corrupt_file() {
        let directory = tempfile::tempdir().unwrap();
        let dir = directory.path().join("plugin-registry");
        let raw = b"demo-plugin-bytes";
        let sha = format_digest(&Sha256::digest(raw));
        write_download_cache(&dir, "demo-cache", &sha, raw);
        assert_eq!(
            read_cached_package(&dir, "demo-cache", &sha).as_deref(),
            Some(raw.as_slice())
        );
        // 摘要不匹配时自动删除坏缓存
        let path = download_cache_path(&dir, "demo-cache", &sha);
        fs::write(&path, b"corrupted").unwrap();
        assert!(read_cached_package(&dir, "demo-cache", &sha).is_none());
        assert!(!path.exists());
    }

    #[test]
    fn remotely_installed_official_plugin_survives_registry_reopen() {
        let directory = tempfile::tempdir().unwrap();
        let registry = Registry::open(directory.path()).unwrap();
        // 模拟 GitHub Actions 构建的官方插件（摘要与本地构建期 OFFICIAL 不同）
        let raw_pkg =
            serde_json::to_vec(&build_package("vocab-typer", "1.0.1", &["native.vocab"])).unwrap();
        let pkg = Arc::new(unpack(&raw_pkg, true).unwrap());
        let sha = format_digest(&pkg.digest);
        let remote_catalog = RemoteCatalog {
            schema: 1,
            updated_at: "2026-12-31T00:00:00Z".into(),
            plugins: vec![RemotePluginEntry {
                id: "vocab-typer".into(),
                manifest: pkg.manifest.clone(),
                icon: pkg.icon.clone(),
                asset_name: None,
                url: "https://github.com/tieshengdetie/work_tool/releases/download/plugins-latest/vocab-typer-1.0.1.wtplugin".into(),
                sha256: sha.clone(),
                size: raw_pkg.len() as u64,
                compressed_size: None,
                target: "any".into(),
            }],
        };
        atomic_write(
            &registry.dir.join(REMOTE_CATALOG_FILE),
            &serde_json::to_vec(&remote_catalog).unwrap(),
        )
        .unwrap();
        registry.install(pkg, Some(&raw_pkg)).unwrap();
        assert!(registry.installed("vocab-typer").is_some());

        // 重启应用（重新 Registry::open）后，已安装的远程官方插件必须仍然保持已安装状态
        let reopened = Registry::open(directory.path()).unwrap();
        let restored = reopened.installed("vocab-typer").expect("should survive restart");
        assert!(restored.official);
        assert_eq!(restored.manifest.version, Version::new(1, 0, 1));

        // 即使后续 CI 重新打包发布了同版本/新版本导致 remote-catalog.json 中的 sha256 变化，重启后本地已安装插件依然不能丢失
        let rotated_catalog = RemoteCatalog {
            schema: 1,
            updated_at: "2026-12-31T12:00:00Z".into(),
            plugins: vec![RemotePluginEntry {
                id: "vocab-typer".into(),
                manifest: restored.manifest.clone(),
                icon: restored.icon.clone(),
                asset_name: Some("vocab-typer-1.0.1-deadbeef.wtplugin.zst".into()),
                url: "https://github.com/tieshengdetie/work_tool/releases/download/plugins-latest/vocab-typer-1.0.1-deadbeef.wtplugin.zst".into(),
                sha256: "f".repeat(64),
                size: raw_pkg.len() as u64,
                compressed_size: Some(1024),
                target: "any".into(),
            }],
        };
        atomic_write(
            &reopened.dir.join(REMOTE_CATALOG_FILE),
            &serde_json::to_vec(&rotated_catalog).unwrap(),
        )
        .unwrap();
        let reopened_after_rotate = Registry::open(directory.path()).unwrap();
        let still_installed = reopened_after_rotate
            .installed("vocab-typer")
            .expect("should survive even after remote catalog sha256 changes");
        assert!(still_installed.official);
    }
    #[test]
    fn retired_plugin_is_removed_during_upgrade_and_cannot_be_reinstalled() {
        let directory = tempfile::tempdir().unwrap();
        let dir = directory.path().join("plugin-registry");
        let releases = dir.join("releases");
        fs::create_dir_all(&releases).unwrap();
        let id = RETIRED_WORKSPACE_CHECK_ID;
        let (raw, package) = local(&build_package(id, "1.0.0", &["storage"]));
        let digest = format_digest(&package.digest);
        let file = releases.join(format!("{digest}.wtplugin"));
        fs::write(&file, &raw).unwrap();
        let path = dir.join("index.json");
        for release in ["bundled", digest.as_str()] {
            fs::write(
                &path,
                serde_json::to_vec(&json!({
                    "entries": {
                        (id): { "release": release, "enabled": true },
                        "json-tools": { "release": "bundled", "enabled": true }
                    }
                }))
                .unwrap(),
            )
            .unwrap();
            let registry = Registry::open(directory.path()).unwrap();
            assert!(registry.installed(id).is_none());
            assert!(registry.installed("json-tools").is_some());
            assert!(!registry
                .catalog(|_| 0)
                .iter()
                .any(|entry| entry.manifest.id == id));
            assert!(registry.install(package.clone(), Some(&raw)).is_err());
            let index: Index = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            assert!(!index.entries.contains_key(id));
        }
        assert!(!file.exists());
    }
    #[test]
    fn screenshot_authority_requires_official_source_id_and_permission() {
        use crate::screenshot::{authorized, ID, PERMISSION};
        let parse = |id, permissions: &[&str], trusted| {
            unpack(&serde_json::to_vec(&build_package(id, "1.0.0", permissions)).unwrap(), trusted)
        };
        assert!(authorized(&parse(ID, &[PERMISSION], true).unwrap()));
        assert!(!authorized(&parse(ID, &[], true).unwrap()));
        assert!(!authorized(&parse("other-plugin", &[], true).unwrap()));
        assert!(parse(ID, &[PERMISSION], false).is_err());
        assert!(parse("other-plugin", &[PERMISSION], true).is_err());
    }

    #[test]
    fn input_matching_checks_shape_and_utf8_byte_limit() {
        let cases: Vec<Value> =
            serde_json::from_str(include_str!("../../tests/fixtures/input-matching.json")).unwrap();
        for case in cases {
            let rule: InputRule = serde_json::from_value(json!({
                "kind": case["kind"],
                "maxBytes": case["maxBytes"],
            }))
            .unwrap();
            assert_eq!(
                rule.matches(case["text"].as_str().unwrap()),
                case["matches"].as_bool().unwrap(),
                "{}",
                case["name"]
            );
        }
    }

    fn load_official_test_package(registry: &Registry, id: &str) -> (Arc<Package>, Option<Vec<u8>>) {
        let pkg = registry.official[id].clone();
        if pkg.is_bundled() {
            return (pkg, None);
        }
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.worktool-packages/official");
        let name = format!("{id}-{}.wtplugin", pkg.manifest.version);
        let raw = fs::read(dir.join(name)).expect("expected built official plugin package");
        let unpacked = Arc::new(unpack(&raw, true).unwrap());
        (unpacked, Some(raw))
    }

    #[test]
    fn bundled_image_preview_can_be_installed_and_disabled() {
        let directory = tempfile::tempdir().unwrap();
        let registry = Registry::open(directory.path()).unwrap();
        let id = "image-preview";
        assert!(registry.installed(id).is_none());
        let (package, raw) = load_official_test_package(&registry, id);
        assert!(package.manifest.permissions.contains("images.remote"));
        registry.install(package, raw.as_deref()).unwrap();
        let package = registry.installed(id).unwrap();
        let (script, style) = package.web_assets().unwrap();
        assert!(!script.is_empty());
        assert!(!style.is_empty());
        let rule = package.manifest.features[0].input.as_ref().unwrap();
        assert!(matches!(rule, InputRule::ImageUrl { .. }));
        let address = "https://example.com/photo.PNG?token=%2b+abc#view";
        let input = format!(" \n{address}\r\n");
        assert!(rule.matches(&input));
        assert_eq!(trim_image_url(&input), address);
        registry.toggle(id, Some(false)).unwrap();
        assert!(registry.installed(id).is_none());
    }
}

#[cfg(test)]
mod packaged_workers {
    use super::*;
    use serde_json::json;

    fn load_worker_pkg(registry: &Registry, id: &str) -> Arc<Package> {
        let pkg = registry.official[id].clone();
        if pkg.is_bundled() {
            return pkg;
        }
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.worktool-packages/official");
        let name = format!("{id}-{}.wtplugin", pkg.manifest.version);
        let raw = fs::read(dir.join(name)).expect("expected built official worker plugin");
        Arc::new(unpack(&raw, true).unwrap())
    }

    #[test]
    fn bundled_platform_workers_launch_and_respond_from_their_package() {
        tauri::async_runtime::block_on(async {
            let directory = tempfile::tempdir().unwrap();
            let registry = Registry::open(directory.path()).unwrap();
            let workers = crate::worker::Workers::new(directory.path().into());
            let authenticator = load_worker_pkg(&registry, "authenticator");
            let snapshot = workers
                .execute(&authenticator, "snapshot", json!({}))
                .await
                .unwrap();
            assert_eq!(snapshot["accounts"], json!([]));
            let question = load_worker_pkg(&registry, "question-lookup");
            let rejected = workers
                .execute(
                    &question,
                    "question_query",
                    json!({ "questionId": "test", "environment": "production" }),
                )
                .await
                .unwrap_err();
            assert!(rejected.contains("question_id 必须是数字"));
            workers.stop("question-lookup").await;
            let snapshot = workers
                .execute(&authenticator, "snapshot", json!({}))
                .await
                .unwrap();
            assert_eq!(snapshot["accounts"], json!([]));
            workers.stop("authenticator").await;
        });
    }
}
