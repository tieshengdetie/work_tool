mod history;
mod native;

use self::history::{combine, image, missing_files, Content, PreferencePatch, Vault};
use crate::{
    models::AppResult,
    registry::Registry,
    runtime,
    shortcut_tap::{ShortcutTap, TapKey},
    windows, AppContext,
};
use arboard::{Clipboard, Error as ClipboardError, ImageData};
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{codecs::png::PngEncoder, ImageEncoder};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    borrow::Cow,
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

pub const ID: &str = "clipboard";
pub const MAIN: &str = "history";
pub const FLOAT: &str = "floating";
#[derive(Clone)]
pub enum PasteTarget {
    External(native::Target),
    Workspace(WebviewWindow),
}

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Bounds {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Shortcuts {
    pub history: Option<String>,
    pub floating: Option<String>,
    pub double_tap: DoubleTapSettings,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct DoubleTapSettings {
    pub key: Option<TapKey>,
    pub floating: bool,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct CachedMeta {
    vault_len: u64,
    preferences: history::Preferences,
    shortcuts: Shortcuts,
    bounds: Option<Bounds>,
}

pub struct Service {
    path: PathBuf,
    meta_path: PathBuf,
    key_service: String,
    data: Mutex<ClipboardState>,
    launcher_target: Mutex<Option<PasteTarget>>,
    recent_target: Mutex<Option<(Instant, native::Target)>>,
    targets: Mutex<HashMap<String, (Instant, PasteTarget)>>,
    workspace_pastes: Mutex<HashMap<String, (String, tokio::sync::oneshot::Sender<bool>)>>,
    geometry_revision: AtomicU64,
    last_double_tap: Mutex<Option<Instant>>,
}

#[derive(Default)]
struct ClipboardState {
    vault: Option<Vault>,
    cached_key: Option<zeroize::Zeroizing<Vec<u8>>>,
    meta: Option<CachedMeta>,
    baseline: Option<i64>,
    own_write: Option<i64>,
    error: String,
    shortcuts_error: String,
    // Pressed shortcut callbacks refer to these parsed combinations.
    registered: HashMap<String, Shortcut>,
}

fn release_unused_heap() {
    #[cfg(target_os = "macos")]
    unsafe {
        extern "C" {
            fn malloc_zone_pressure_relief(
                zone: *mut std::ffi::c_void,
                goal: usize,
            ) -> usize;
        }
        malloc_zone_pressure_relief(std::ptr::null_mut(), 0);
    }
}

impl ClipboardState {
    fn sync_meta_from_vault(&mut self, vault_path: & std::path::Path, meta_path: &std::path::Path) {
        if let Some(vault) = self.vault.as_ref() {
            self.cached_key = Some(vault.key().clone());
            let vault_len = std::fs::metadata(vault_path)
                .map(|item| item.len())
                .unwrap_or(0);
            let meta = CachedMeta {
                vault_len,
                preferences: vault.history.preferences.clone(),
                shortcuts: vault.history.shortcuts.clone(),
                bounds: vault.history.bounds,
            };
            if vault_len > 0 {
                if let Ok(encoded) = serde_json::to_vec(&meta) {
                    if let Ok(staged) = crate::local::staged_file(meta_path, &encoded) {
                        let _ = staged.persist(meta_path);
                    }
                }
            }
            self.meta = Some(meta);
        }
    }
}

fn has_open_clipboard_window(app: &AppHandle) -> bool {
    app.webview_windows()
        .keys()
        .any(|label| runtime::is_clipboard_window(app, label))
}

fn evict_vault_if_idle(app: &AppHandle, service: &Service, data: &mut ClipboardState) {
    data.sync_meta_from_vault(&service.path, &service.meta_path);
    if !has_open_clipboard_window(app) && data.vault.take().is_some() {
        release_unused_heap();
    }
}

impl Service {
    pub fn new(directory: PathBuf, identifier: &str) -> Self {
        Self {
            path: directory.join("clipboard-history.enc"),
            meta_path: directory.join("clipboard-meta.json"),
            key_service: format!("{identifier}.clipboard"),
            data: Mutex::new(ClipboardState::default()),
            launcher_target: Mutex::new(None),
            recent_target: Mutex::new(None),
            targets: Mutex::new(HashMap::new()),
            workspace_pastes: Mutex::new(HashMap::new()),
            geometry_revision: AtomicU64::new(0),
            last_double_tap: Mutex::new(None),
        }
    }
    fn vault<'a>(&self, data: &'a mut ClipboardState) -> AppResult<&'a mut Vault> {
        if data.vault.is_none() {
            let vault = Vault::open_with_cached_key(
                self.path.clone(),
                &self.key_service,
                data.cached_key.as_ref(),
            )?;
            data.vault = Some(vault);
            data.sync_meta_from_vault(&self.path, &self.meta_path);
        }
        Ok(data.vault.as_mut().unwrap())
    }
    fn meta<'a>(&self, data: &'a mut ClipboardState) -> AppResult<&'a CachedMeta> {
        if data.meta.is_none() {
            let Ok(vault_stat) = std::fs::metadata(&self.path) else {
                let _ = std::fs::remove_file(&self.meta_path);
                data.meta = Some(CachedMeta::default());
                return Ok(data.meta.as_ref().unwrap());
            };
            let loaded_sidecar = std::fs::read(&self.meta_path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<CachedMeta>(&bytes).ok())
                .filter(|meta| {
                    meta.vault_len == vault_stat.len() && meta.preferences.validate().is_ok()
                });
            if let Some(meta) = loaded_sidecar {
                data.meta = Some(meta);
            } else {
                self.vault(data)?;
            }
        }
        Ok(data.meta.as_ref().unwrap())
    }
}

fn installed(app: &AppHandle) -> bool {
    app.state::<Registry>()
        .installed(ID)
        .is_some_and(|package| {
            package.official && package.manifest.permissions.contains("native.clipboard")
        })
}

fn changed(app: &AppHandle) {
    let _ = app.emit("clipboard:changed", ());
}

pub fn remember_launcher(app: &AppHandle, from_floating_button: bool) {
    if !installed(app) {
        return;
    }
    if let Some(target) = capture_paste_target(app).or_else(|| {
        from_floating_button
            .then(|| recent_target(app))
            .flatten()
            .map(PasteTarget::External)
    }) {
        *app.state::<Service>().launcher_target.lock().unwrap() = Some(target);
    } else if !app
        .get_webview_window("launcher")
        .is_some_and(|window| window.is_focused().unwrap_or(false))
    {
        *app.state::<Service>().launcher_target.lock().unwrap() = None;
    }
}

fn recent_target_entry(app: &AppHandle) -> Option<(Instant, native::Target)> {
    app.state::<Service>()
        .recent_target
        .lock()
        .unwrap()
        .as_ref()
        .filter(|(at, _)| at.elapsed() <= Duration::from_millis(1500))
        .cloned()
}

fn recent_target(app: &AppHandle) -> Option<native::Target> {
    recent_target_entry(app)
        .map(|(_, target)| target)
        .or_else(|| {
            native::last_external_target()
                .filter(|(age, _)| *age <= Duration::from_millis(1500))
                .map(|(_, target)| target)
        })
}

pub fn floating_focused(app: &AppHandle, label: &str) {
    let now = Instant::now();
    let candidate = recent_target_entry(app).or_else(|| {
        native::last_external_target()
            .and_then(|(age, target)| now.checked_sub(age).map(|at| (at, target)))
    });
    if let Some((captured_at, target)) = candidate {
        let service = app.state::<Service>();
        let mut targets = service.targets.lock().unwrap();
        let should_update = match targets.get(label) {
            Some((bound_at, _)) if bound_at.elapsed() <= Duration::from_millis(120) => false,
            Some((bound_at, PasteTarget::Workspace(_))) => {
                captured_at > *bound_at && captured_at.duration_since(*bound_at) > Duration::from_millis(150)
            }
            _ => true,
        };
        if should_update {
            targets.insert(label.into(), (now, PasteTarget::External(target)));
        }
    }
}

pub fn workspace_focused(app: &AppHandle, label: &str) {
    let Some(window) = app.get_webview_window(label) else {
        return;
    };
    let now = Instant::now();
    let service = app.state::<Service>();
    let mut targets = service.targets.lock().unwrap();
    for (_, entry) in targets.iter_mut() {
        *entry = (now, PasteTarget::Workspace(window.clone()));
    }
}

fn capture_paste_target(app: &AppHandle) -> Option<PasteTarget> {
    if let Some(target) = native::capture_target() {
        return Some(PasteTarget::External(target));
    }
    app.webview_windows()
        .into_values()
        .find(|window| window.is_focused().unwrap_or(false))
        .filter(|window| runtime::accepts_workspace_paste(&app.state(), window.label()))
        .map(PasteTarget::Workspace)
}

pub fn launcher_target(app: &AppHandle) -> Option<PasteTarget> {
    app.state::<Service>()
        .launcher_target
        .lock()
        .unwrap()
        .clone()
}

pub fn bind_target(window: &WebviewWindow, target: Option<PasteTarget>) {
    let service = window.state::<Service>();
    let mut targets = service.targets.lock().unwrap();
    if let Some(target) = target {
        targets.insert(window.label().into(), (Instant::now(), target));
    } else {
        targets.remove(window.label());
    }
}

pub fn forget(app: &AppHandle, label: &str) {
    let service = app.state::<Service>();
    service.targets.lock().unwrap().retain(|source, (_, target)| {
        source != label
            && !matches!(target, PasteTarget::Workspace(window) if window.label() == label)
    });
    service
        .workspace_pastes
        .lock()
        .unwrap()
        .retain(|_, (target, _)| target != label);
    let mut data = service.data.lock().unwrap();
    evict_vault_if_idle(app, &service, &mut data);
}

pub fn finish_workspace_paste(app: &AppHandle, label: &str, id: String, applied: bool) {
    let service = app.state::<Service>();
    let mut requests = service.workspace_pastes.lock().unwrap();
    if requests.get(&id).is_some_and(|(target, _)| target == label) {
        if let Some((_, reply)) = requests.remove(&id) {
            let _ = reply.send(applied);
        }
    }
}

async fn paste_into_workspace(
    source: &WebviewWindow,
    target: &WebviewWindow,
    text: &str,
) -> AppResult<()> {
    let app = source.app_handle();
    if !runtime::accepts_workspace_paste(&app.state(), target.label())
        || !target.is_visible().unwrap_or(false)
    {
        return Err("原插件窗口已关闭或隐藏".into());
    }
    let id = format!("{:032x}", rand::random::<u128>());
    let (reply, received) = tokio::sync::oneshot::channel();
    let service = app.state::<Service>();
    service
        .workspace_pastes
        .lock()
        .unwrap()
        .insert(id.clone(), (target.label().into(), reply));
    let result = async {
        source.hide().map_err(|_| "无法收起剪贴板窗口")?;
        target.set_focus().map_err(|_| "无法恢复原插件窗口")?;
        app.emit_to(
            tauri::EventTarget::webview_window(target.label()),
            "workspace:clipboard-paste",
            json!({ "id": id, "text": text }),
        )
        .map_err(|_| "无法将内容送回原插件窗口")?;
        match tokio::time::timeout(Duration::from_secs(2), received).await {
            Ok(Ok(true)) => Ok(()),
            _ => Err("原插件窗口没有可用的文本输入框".into()),
        }
    }
    .await;
    service.workspace_pastes.lock().unwrap().remove(&id);
    if result.is_err() {
        let _ = source.show();
    }
    result
}

pub fn position_floating(window: &WebviewWindow) -> tauri::Result<()> {
    let monitor = window
        .cursor_position()
        .and_then(|cursor| window.monitor_from_point(cursor.x, cursor.y))
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return Ok(());
    };
    let area = monitor.work_area();
    let scale = monitor.scale_factor();
    let margin = (12.0 * scale).round() as u32;
    let saved = {
        let service = window.state::<Service>();
        let mut data = service.data.lock().unwrap();
        service.meta(&mut data).ok().and_then(|meta| meta.bounds)
    };
    let wanted = saved
        .map(|bounds| PhysicalSize::new(bounds.width, bounds.height))
        .unwrap_or_else(|| tauri::LogicalSize::new(440.0, 565.0).to_physical::<u32>(scale));
    // Move to the selected monitor before sizing so the native frame uses its DPI.
    window.set_position(bottom_right(area.position, area.size, wanted, margin))?;
    let inner = window.inner_size()?;
    let outer = window.outer_size()?;
    let width = area
        .size
        .width
        .saturating_sub(outer.width.saturating_sub(inner.width));
    let height = area
        .size
        .height
        .saturating_sub(outer.height.saturating_sub(inner.height));
    let size = PhysicalSize::new(
        wanted.width.min(width).max(1),
        wanted.height.min(height).max(1),
    );
    if inner != size {
        window.set_size(size)?;
    }
    window.set_position(bottom_right(
        area.position,
        area.size,
        window.outer_size()?,
        margin,
    ))
}

fn bottom_right(
    origin: PhysicalPosition<i32>,
    work: PhysicalSize<u32>,
    outer: PhysicalSize<u32>,
    margin: u32,
) -> PhysicalPosition<i32> {
    PhysicalPosition::new(
        origin.x
            + work
                .width
                .saturating_sub(outer.width)
                .saturating_sub(margin) as i32,
        origin.y
            + work
                .height
                .saturating_sub(outer.height)
                .saturating_sub(margin) as i32,
    )
}

#[cfg(test)]
mod positioning_tests {
    use super::*;

    #[test]
    fn fits_against_work_area_right_and_bottom_on_an_offset_monitor() {
        let origin = PhysicalPosition::new(-1920, 40);
        let outer = PhysicalSize::new(550, 700);
        assert_eq!(
            bottom_right(origin, PhysicalSize::new(1920, 1000), outer, 15),
            PhysicalPosition::new(-565, 325),
        );
        assert_eq!(
            bottom_right(origin, PhysicalSize::new(350, 340), outer, 15),
            origin,
        );
    }
}

pub fn remember_bounds(app: &AppHandle, label: &str) {
    let service = app.state::<Service>();
    let revision = service.geometry_revision.fetch_add(1, Ordering::Relaxed) + 1;
    let app = app.clone();
    let label = label.to_owned();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(220)).await;
        let service = app.state::<Service>();
        if service.geometry_revision.load(Ordering::Relaxed) != revision
            || !runtime::is_floating_clipboard(&app, &label)
        {
            return;
        }
        let Some(window) = app.get_webview_window(&label) else {
            return;
        };
        if !window.is_visible().unwrap_or(false) || window.is_maximized().unwrap_or(false) {
            return;
        }
        if let (Ok(position), Ok(size)) = (window.outer_position(), window.inner_size()) {
            if size.width == 0 || size.height == 0 {
                return;
            }
            store_bounds(
                &service,
                Bounds {
                    x: position.x,
                    y: position.y,
                    width: size.width,
                    height: size.height,
                },
            );
        }
    });
}

fn store_bounds(service: &Service, bounds: Bounds) {
    let mut data = service.data.lock().unwrap();
    let Ok(vault) = service.vault(&mut data) else {
        return;
    };
    if vault
        .history
        .bounds
        .is_some_and(|saved| saved.width == bounds.width && saved.height == bounds.height)
    {
        return;
    }
    let mut next = vault.history.clone();
    next.bounds = Some(bounds);
    let _ = vault.commit(next);
    data.sync_meta_from_vault(&service.path, &service.meta_path);
}

fn should_capture_clipboard(app: &AppHandle) -> bool {
    let service = app.state::<Service>();
    let mut data = service.data.lock().unwrap();
    let recording = data
        .meta
        .as_ref()
        .is_some_and(|meta| meta.preferences.recording);
    if !recording {
        return false;
    }
    let sequence = native::sequence();
    if sequence < 0 || data.baseline == Some(sequence) {
        return false;
    }
    if data.baseline.is_none() || data.own_write == Some(sequence) {
        data.baseline = Some(sequence);
        data.own_write = None;
        return false;
    }
    true
}

pub fn start(app: &AppHandle) {
    native::init_observer();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if installed(&app) {
            let _ = tauri::async_runtime::spawn_blocking({
                let app = app.clone();
                move || update_registration(&app)
            })
            .await;
        }
        let mut tick = tokio::time::interval(Duration::from_millis(180));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            if app.state::<AppContext>().quitting.load(Ordering::Relaxed) {
                return;
            }
            if !installed(&app) {
                continue;
            }
            #[cfg(not(target_os = "macos"))]
            if let Some(target) = native::capture_target() {
                *app.state::<Service>().recent_target.lock().unwrap() =
                    Some((Instant::now(), target));
            }
            if !should_capture_clipboard(&app) {
                continue;
            }
            let handle = app.clone();
            if tauri::async_runtime::spawn_blocking(move || capture(&handle))
                .await
                .unwrap_or(false)
            {
                changed(&app);
            }
        }
    });
}

pub async fn installation_changed(app: &AppHandle) {
    if !installed(app) {
        app.state::<ShortcutTap>().set_clipboard(None);
        let service = app.state::<Service>();
        let mut data = service.data.lock().unwrap();
        data.baseline = None;
        unregister_all(app, &mut data);
        return;
    }
    let app = app.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || update_registration(&app)).await;
}

fn capture(app: &AppHandle) -> bool {
    // Recheck installation while holding state so disable/uninstall completes after any in-flight capture.
    let service = app.state::<Service>();
    let mut data = service.data.lock().unwrap();
    if !installed(app) {
        return false;
    }
    let recording = service
        .meta(&mut data)
        .is_ok_and(|meta| meta.preferences.recording);
    if !recording {
        return false;
    }
    let sequence = native::sequence();
    if sequence < 0 || data.baseline == Some(sequence) {
        return false;
    }
    if data.baseline.is_none() || data.own_write == Some(sequence) {
        data.baseline = Some(sequence);
        data.own_write = None;
        return false;
    }
    if service.vault(&mut data).is_err() {
        return false;
    }
    let sample = read_native();
    if sequence != native::sequence() {
        evict_vault_if_idle(app, &service, &mut data);
        return false;
    }
    let mut next = data.vault.as_ref().unwrap().history.clone();
    match sample {
        Ok(content) => {
            data.baseline = Some(sequence);
            data.own_write = None;
            let was_error = !data.error.is_empty();
            data.error.clear();
            if let Some(content) = content {
                if next.record(content, chrono::Utc::now().timestamp_millis()) {
                    if let Err(error) = data.vault.as_mut().unwrap().commit(next) {
                        data.error = error;
                    }
                    evict_vault_if_idle(app, &service, &mut data);
                    return true;
                }
            }
            evict_vault_if_idle(app, &service, &mut data);
            was_error
        }
        Err(error) => {
            let changed = data.error != error;
            data.error = error;
            evict_vault_if_idle(app, &service, &mut data);
            changed
        }
    }
}

fn optional<T>(result: Result<T, ClipboardError>) -> AppResult<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(ClipboardError::ContentNotAvailable) => Ok(None),
        Err(_) => Err("暂时无法读取系统剪贴板，正在重试".into()),
    }
}

fn read_native() -> AppResult<Option<Content>> {
    let mut clipboard = Clipboard::new().map_err(|_| "系统剪贴板暂时不可用")?;
    if let Some(paths) = optional(clipboard.get().file_list())? {
        if !paths.is_empty()
            && paths
                .iter()
                .all(|path| path.is_absolute() && path.to_str().is_some())
        {
            return Ok(Some(Content::Files { paths }));
        }
    }
    let captured = optional(clipboard.get_image());
    #[cfg(target_os = "macos")]
    let captured = if !matches!(captured, Ok(Some(_))) {
        match native::read_png()? {
            Some(png) => Ok(Some(png)),
            None => captured,
        }
    } else {
        captured
    };
    if let Some(data) = captured? {
        let width = data.width as u32;
        let height = data.height as u32;
        if data.bytes.len() > 128 * history::MIB {
            return Ok(None);
        }
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(&data.bytes, width, height, image::ExtendedColorType::Rgba8)
            .map_err(|_| "无法读取剪贴板图像")?;
        return Ok(Some(image(png, width, height)));
    }
    optional(clipboard.get_text())
        .map(|text| text.filter(|text| !text.is_empty()).map(Content::text))
}

fn check_files(paths: &[PathBuf]) -> AppResult<()> {
    let missing = missing_files(paths);
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!(
        "以下文件或文件夹已移动、删除或不可访问：\n{}",
        missing
            .iter()
            .map(|path| path.to_string_lossy())
            .collect::<Vec<_>>()
            .join("\n")
    ))
}

fn image_thumbnail(bytes: &[u8]) -> AppResult<String> {
    let source = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map_err(|_| "无法解码已保存图像")?;
    const MAX_EDGE: u32 = 128;
    if source.width() <= MAX_EDGE && source.height() <= MAX_EDGE {
        return Ok(format!("data:image/png;base64,{}", STANDARD.encode(bytes)));
    }
    let thumbnail = source.thumbnail(MAX_EDGE, MAX_EDGE).into_rgba8();
    let mut encoded = Vec::new();
    PngEncoder::new(&mut encoded)
        .write_image(
            &thumbnail,
            thumbnail.width(),
            thumbnail.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|_| "无法生成图像缩略图")?;
    Ok(format!("data:image/png;base64,{}", STANDARD.encode(encoded)))
}

#[cfg(test)]
mod thumbnail_tests {
    use super::*;

    #[test]
    fn bounds_thumbnail_without_distorting_aspect_ratio() {
        let pixels = image::RgbaImage::from_pixel(512, 256, image::Rgba([23, 50, 71, 172]));
        let mut bytes = Vec::new();
        PngEncoder::new(&mut bytes)
            .write_image(&pixels, 512, 256, image::ExtendedColorType::Rgba8)
            .unwrap();
        let url = image_thumbnail(&bytes).unwrap();
        let thumbnail = STANDARD
            .decode(url.strip_prefix("data:image/png;base64,").unwrap())
            .unwrap();
        let thumbnail = image::load_from_memory_with_format(&thumbnail, image::ImageFormat::Png)
            .unwrap()
            .into_rgba8();
        assert_eq!(thumbnail.dimensions(), (128, 64));
        assert_eq!(thumbnail.get_pixel(0, 0).0[3], 172);
    }
}

fn write_native(content: &Content) -> AppResult<()> {
    let mut clipboard = Clipboard::new().map_err(|_| "系统剪贴板暂时不可用")?;
    let writer = clipboard.set();
    #[cfg(windows)]
    let writer = {
        use arboard::SetExtWindows;
        writer.exclude_from_cloud()
    };
    match content {
        Content::Text { text, .. } => writer.text(text),
        Content::Files { paths } => {
            check_files(paths)?;
            writer.file_list(paths)
        }
        Content::Image { png, .. } => {
            let rgba = image::load_from_memory_with_format(png, image::ImageFormat::Png)
                .map_err(|_| "无法解码已保存图像")?
                .into_rgba8();
            writer.image(ImageData {
                width: rgba.width() as usize,
                height: rgba.height() as usize,
                bytes: Cow::Owned(rgba.into_raw()),
            })
        }
    }
    .map_err(|_| "无法将内容写入系统剪贴板".into())
}

fn get_arg<T: DeserializeOwned>(args: &Value, key: &str) -> AppResult<T> {
    serde_json::from_value(args.get(key).cloned().unwrap_or(Value::Null))
        .map_err(|_| format!("剪贴板参数无效：{key}"))
}

fn prepare(app: &AppHandle, ids: &[String]) -> AppResult<std::sync::Arc<Content>> {
    let service = app.state::<Service>();
    let mut state = service.data.lock().unwrap();
    let vault = service.vault(&mut state)?;
    combine(
        &vault.history.resolve(ids)?,
        &vault.history.preferences.separator,
    )
}

pub async fn request(
    app: &AppHandle,
    window: WebviewWindow,
    operation: &str,
    args: Value,
) -> AppResult<Value> {
    if !installed(app) {
        return Err("剪贴板插件未启用".into());
    }
    if matches!(operation, "copy" | "paste" | "drag") {
        let ids: Vec<String> = get_arg(&args, "ids")?;
        let content = prepare(app, &ids)?;
        if operation == "drag" {
            let data = match content.as_ref() {
                Content::Files { paths } => {
                    check_files(paths)?;
                    native::DragData::Files(paths.clone())
                }
                Content::Image { png, .. } => native::DragData::Image(png.as_ref().to_vec()),
                _ => return Err("只有单张图像或文件列表可拖出".into()),
            };
            native::drag(window, data).await?;
            return Ok(Value::Null);
        }
        let target = app
            .state::<Service>()
            .targets
            .lock()
            .unwrap()
            .get(window.label())
            .map(|(_, target)| target.clone());
        let handle = app.clone();
        let clipboard_content = content.clone();
        let sequence = tauri::async_runtime::spawn_blocking(move || {
            let service = handle.state::<Service>();
            let mut state = service.data.lock().unwrap();
            write_native(&clipboard_content)?;
            let sequence = native::sequence();
            state.baseline = Some(sequence);
            state.own_write = Some(sequence);
            Ok::<_, String>(sequence)
        })
        .await
        .map_err(|_| "系统剪贴板操作中断")??;
        if operation == "paste" {
            let result = match target {
                Some(PasteTarget::Workspace(target)) => match content.as_ref() {
                    Content::Text { text, .. } => {
                        paste_into_workspace(&window, &target, text).await
                    }
                    _ => Err("WorkTool 插件只能直接粘贴文本".into()),
                },
                target => {
                    let external = target.and_then(|target| match target {
                        PasteTarget::External(target) => Some(target),
                        PasteTarget::Workspace(_) => None,
                    });
                    native::paste(&window, external, sequence).await
                }
            };
            return match result {
                Ok(()) => Ok(json!({ "pasted": true })),
                Err(error) => Ok(
                    json!({ "pasted": false, "notice": format!("已复制。{error}，请手动粘贴。") }),
                ),
            };
        }
        return Ok(json!({ "pasted": false, "notice": "已复制到剪贴板" }));
    }
    if operation == "close" {
        window.destroy().map_err(|_| "无法关闭剪贴板窗口")?;
        return Ok(Value::Null);
    }
    if matches!(operation, "settings" | "shortcuts") {
        window.hide().map_err(|_| "无法收起剪贴板窗口")?;
        windows::show_panel(app, Some("clipboard-settings"));
        return Ok(Value::Null);
    }
    let op = operation.to_owned();
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || update(&handle, &op, args))
        .await
        .map_err(|_| "剪贴板操作中断")?
}

fn update(app: &AppHandle, operation: &str, args: Value) -> AppResult<Value> {
    let service = app.state::<Service>();
    let mut data = service.data.lock().unwrap();
    let message = data.error.clone();
    let shortcut_error = data.shortcuts_error.clone();
    if operation == "settings" {
        let meta = service.meta(&mut data)?.clone();
        evict_vault_if_idle(app, &service, &mut data);
        return Ok(json!({
            "preferences": meta.preferences,
            "shortcuts": meta.shortcuts,
            "shortcutError": shortcut_error,
        }));
    }
    let vault = service.vault(&mut data)?;
    match operation {
        "thumbnails" => {
            let ids: Vec<String> = get_arg(&args, "ids")?;
            if ids.len() > 4 {
                return Err("每批最多读取四张剪贴板缩略图".into());
            }
            let items: Vec<_> = ids
                .into_iter()
                .filter_map(|id| {
                    let content = vault
                        .history
                        .resolve(std::slice::from_ref(&id))
                        .ok()?
                        .pop()?;
                    Some((id, content))
                })
                .collect();
            drop(data);
            let thumbnails: HashMap<_, _> = items
                .into_iter()
                .filter_map(|(id, content)| {
                    let Content::Image { png, .. } = content.as_ref() else {
                        return None;
                    };
                    image_thumbnail(png).ok().map(|thumbnail| (id, thumbnail))
                })
                .collect();
            return Ok(json!(thumbnails));
        }
        "list" => {
            let category: String = get_arg(&args, "category")?;
            let query: String = get_arg(&args, "query")?;
            if query.len() > 4096 {
                return Err("搜索内容太长".into());
            }
            let offset: usize = get_arg(&args, "offset")?;
            return Ok(
                json!({ "entries": vault.history.list(&category, &query, offset),
                "preferences": vault.history.preferences, "shortcuts": vault.history.shortcuts,
                "error": message, "shortcutError": shortcut_error }),
            );
        }
        "detail" => {
            let id: String = get_arg(&args, "id")?;
            let items = vault.history.resolve(&[id])?;
            return match items[0].as_ref() {
                Content::Text { text, .. } => Ok(json!({ "text": text })),
                Content::Files { paths } => {
                    Ok(json!({ "paths": paths, "missing": missing_files(paths) }))
                }
                Content::Image { png, .. } => Ok(json!({
                    "image": format!("data:image/png;base64,{}", STANDARD.encode(png.as_ref()))
                })),
            };
        }
        _ => {}
    }
    let mut next = vault.history.clone();
    let before = next.preferences.recording;
    match operation {
        "preferences" => {
            get_arg::<PreferencePatch>(&args, "preferences")?.apply(&mut next.preferences)?;
            if next.preferences.recording && native::sequence() < 0 {
                return Err("当前平台不支持后台剪贴板记录".into());
            }
            next.trim();
        }
        "star" | "remove" => {
            let ids: Vec<String> = get_arg(&args, "ids")?;
            next.resolve(&ids)?;
            let selected: std::collections::HashSet<_> = ids.iter().collect();
            if operation == "remove" {
                next.entries.retain(|entry| !selected.contains(&entry.id));
            } else {
                let value: bool = get_arg(&args, "value")?;
                for entry in next
                    .entries
                    .iter_mut()
                    .filter(|entry| selected.contains(&entry.id))
                {
                    entry.starred = value;
                }
                next.trim();
            }
        }
        "clear" => {
            let keep: bool = get_arg(&args, "keepFavorites")?;
            next.entries.retain(|entry| keep && entry.starred);
        }
        _ => return Err("未知的剪贴板操作".into()),
    }
    let recording = next.preferences.recording;
    vault.commit(next)?;
    if before != recording && recording {
        data.baseline = Some(native::sequence());
    }
    if !recording {
        data.baseline = None;
        data.error.clear();
    }
    evict_vault_if_idle(app, &service, &mut data);
    drop(data);
    changed(app);
    Ok(Value::Null)
}

fn shortcut_for(feature: &str, shortcuts: &Shortcuts) -> AppResult<Option<String>> {
    match feature {
        MAIN => Ok(shortcuts.history.clone()),
        FLOAT => Ok(shortcuts.floating.clone()),
        _ => Err("未知的剪贴板入口".into()),
    }
}

pub fn dispatch_double_tap(app: &AppHandle, workspace: Option<(TapKey, WebviewWindow)>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if windows::is_shortcut_recording(&app) || !installed(&app) {
            return;
        }
        let service = app.state::<Service>();
        let settings = {
            let mut data = service.data.lock().unwrap();
            service
                .meta(&mut data)
                .ok()
                .map(|meta| meta.shortcuts.double_tap)
        };
        let Some(settings) = settings.filter(|settings| {
            settings.key.is_some()
                && workspace
                    .as_ref()
                    .is_none_or(|(key, _)| settings.key == Some(*key))
        }) else {
            return;
        };
        {
            let mut recent = service.last_double_tap.lock().unwrap();
            let now = Instant::now();
            if recent.is_some_and(|last| now.duration_since(last) < Duration::from_millis(250)) {
                return;
            }
            *recent = Some(now);
        }
        let target = workspace
            .map(|(_, window)| PasteTarget::Workspace(window))
            .or_else(|| capture_paste_target(&app));
        let feature = if settings.floating { FLOAT } else { MAIN };
        launch_shortcut(&app, feature.to_owned(), target).await;
    });
}

async fn launch_shortcut(app: &AppHandle, feature: String, target: Option<PasteTarget>) {
    if let Err(error) = runtime::launch(app, ID.into(), Some(feature), None, false, target).await {
        let _ = app.emit("app:notice", error);
    }
}

fn register(app: &AppHandle, feature: &str, combination: Shortcut) -> AppResult<()> {
    let feature = feature.to_owned();
    app.global_shortcut()
        .on_shortcut(combination, move |app, _, event| {
            if event.state != ShortcutState::Pressed || !installed(app) {
                return;
            }
            if windows::captured_shortcut(app, &combination.to_string()) {
                return;
            }
            let target = capture_paste_target(app);
            let (app, feature) = (app.clone(), feature.clone());
            tauri::async_runtime::spawn(async move {
                launch_shortcut(&app, feature, target).await;
            });
        })
        .map_err(|_| "组合键已被系统或其他应用占用".into())
}

fn unregister_all(app: &AppHandle, data: &mut ClipboardState) {
    for (_, shortcut) in data.registered.drain() {
        let _ = app.global_shortcut().unregister(shortcut);
    }
}

fn update_registration(app: &AppHandle) {
    let service = app.state::<Service>();
    let shortcuts = {
        let mut data = service.data.lock().unwrap();
        let Ok(meta) = service.meta(&mut data) else {
            return;
        };
        let shortcuts = meta.shortcuts.clone();
        data.baseline = Some(native::sequence());
        data.shortcuts_error.clear();
        // 启动阶段读取完快捷键和录制配置后立即释放解密后的历史条目，不常驻大体积文本与图片。
        evict_vault_if_idle(app, &service, &mut data);
        shortcuts
    };
    let tap = app.state::<ShortcutTap>();
    if let Some(key) = shortcuts.double_tap.key {
        let result = if tap.launcher_key() == Some(key) {
            Err("该双击按键已用于唤起 WorkTool".into())
        } else {
            tap.prepare(app, Some(key), false)
        };
        match result {
            Ok(()) => tap.set_clipboard(Some(key)),
            Err(error) => {
                tap.set_clipboard(None);
                service.data.lock().unwrap().shortcuts_error = error;
            }
        }
    }
    for feature in [MAIN, FLOAT] {
        if service
            .data
            .lock()
            .unwrap()
            .registered
            .contains_key(feature)
        {
            continue;
        }
        if let Ok(Some(value)) = shortcut_for(feature, &shortcuts) {
            let result = windows::parse_shortcut(&value).and_then(|shortcut| {
                if app.global_shortcut().is_registered(shortcut) {
                    return Err("组合键已被 WorkTool 占用".into());
                }
                register(app, feature, shortcut)?;
                Ok(shortcut)
            });
            let mut data = service.data.lock().unwrap();
            match result {
                Ok(shortcut) => {
                    data.registered.insert(feature.into(), shortcut);
                }
                Err(error) => {
                    data.shortcuts_error = format!("{value} 注册失败。{error}");
                }
            }
        }
    }
}

#[tauri::command]
pub async fn clipboard_shortcuts(app: AppHandle, window: WebviewWindow) -> AppResult<Shortcuts> {
    crate::commands::settings_only(&window)?;
    if !installed(&app) {
        return Err("请安装并启用剪贴板插件".into());
    }
    let service = app.state::<Service>();
    let mut data = service.data.lock().unwrap();
    let shortcuts = service.meta(&mut data)?.shortcuts.clone();
    evict_vault_if_idle(&app, &service, &mut data);
    Ok(shortcuts)
}

#[tauri::command]
pub async fn save_clipboard_shortcut(
    app: AppHandle,
    window: WebviewWindow,
    feature: String,
    value: Option<String>,
) -> AppResult<Shortcuts> {
    crate::commands::settings_only(&window)?;
    if !installed(&app) {
        return Err("请安装并启用剪贴板插件".into());
    }
    let context = app.state::<AppContext>();
    let _guard = context.mutation.lock().await;
    let launcher = context.local.lock().await.preferences().shortcut;
    let service = app.state::<Service>();
    let (mut next, own) = {
        let mut data = service.data.lock().unwrap();
        let own = data.registered.get(&feature).copied();
        let vault = service.vault(&mut data)?;
        shortcut_for(&feature, &vault.history.shortcuts)?;
        (vault.history.shortcuts.clone(), own)
    };
    let value = value.filter(|value| !value.trim().is_empty());
    let shortcut = value.as_deref().map(windows::parse_shortcut).transpose()?;
    let other = if feature == MAIN {
        next.floating.as_ref()
    } else {
        next.history.as_ref()
    };
    let other = other.and_then(|value| windows::parse_shortcut(value).ok());
    if let Some(shortcut) = shortcut {
        if Some(shortcut) == other
            || windows::parse_shortcut(&launcher).ok() == Some(shortcut)
            || crate::screenshot::conflicts(&app, shortcut)
            || (Some(shortcut) != own && app.global_shortcut().is_registered(shortcut))
        {
            return Err("组合键与 WorkTool 中的其他快捷键冲突".into());
        }
        if Some(shortcut) != own {
            register(&app, &feature, shortcut)?;
        }
    }
    if feature == MAIN {
        next.history = value;
    } else {
        next.floating = value;
    }
    let result = (|| {
        let mut data = service.data.lock().unwrap();
        let vault = service.vault(&mut data)?;
        let mut updated = vault.history.clone();
        updated.shortcuts = next.clone();
        vault.commit(updated)?;
        if let Some(shortcut) = shortcut {
            data.registered.insert(feature, shortcut);
        } else {
            data.registered.remove(&feature);
        }
        data.shortcuts_error.clear();
        evict_vault_if_idle(&app, &service, &mut data);
        Ok::<_, String>(())
    })();
    if result.is_err() {
        if let Some(registered) = shortcut.filter(|registered| Some(*registered) != own) {
            let _ = app.global_shortcut().unregister(registered);
        }
    }
    result?;
    if let Some(old) = own.filter(|old| Some(*old) != shortcut) {
        let _ = app.global_shortcut().unregister(old);
    }
    changed(&app);
    Ok(next)
}

pub fn conflicts_with_launcher(app: &AppHandle, shortcut: Shortcut) -> bool {
    if !installed(app) {
        return false;
    }
    let service = app.state::<Service>();
    let mut state = service.data.lock().unwrap();
    service.meta(&mut state).is_ok_and(|meta| {
        let keys = &meta.shortcuts;
        [keys.history.as_ref(), keys.floating.as_ref()]
            .into_iter()
            .flatten()
            .any(|key| windows::parse_shortcut(key).ok() == Some(shortcut))
    })
}

pub fn conflicts_with_double_tap(app: &AppHandle, key: Option<TapKey>) -> bool {
    if key.is_none() || !installed(app) {
        return false;
    }
    let service = app.state::<Service>();
    let mut data = service.data.lock().unwrap();
    service
        .meta(&mut data)
        .is_ok_and(|meta| meta.shortcuts.double_tap.key == key)
}

#[tauri::command]
pub async fn clipboard_settings(
    app: AppHandle,
    window: WebviewWindow,
    operation: String,
    args: Option<Value>,
) -> AppResult<Value> {
    crate::commands::settings_only(&window)?;
    if !installed(&app) {
        return Err("请安装并启用剪贴板插件".into());
    }
    let args = args.unwrap_or_default();
    if operation == "doubleTap" {
        let settings: DoubleTapSettings = get_arg(&args, "settings")?;
        let context = app.state::<AppContext>();
        let _guard = context.mutation.lock().await;
        let launcher = context.local.lock().await.preferences().double_tap_key;
        if settings.key.is_some() && settings.key == launcher {
            return Err("该双击按键已用于唤起 WorkTool，请选择其他按键".into());
        }
        let tap = app.state::<ShortcutTap>();
        tap.prepare(&app, settings.key, true)?;
        let service = app.state::<Service>();
        {
            let mut data = service.data.lock().unwrap();
            let vault = service.vault(&mut data)?;
            let mut next = vault.history.clone();
            next.shortcuts.double_tap = settings;
            vault.commit(next)?;
            data.shortcuts_error.clear();
            evict_vault_if_idle(&app, &service, &mut data);
        }
        tap.set_clipboard(settings.key);
        changed(&app);
        return Ok(Value::Null);
    }
    if !matches!(operation.as_str(), "settings" | "preferences" | "clear") {
        return Err("未知的剪贴板设置操作".into());
    }
    tauri::async_runtime::spawn_blocking(move || update(&app, &operation, args))
        .await
        .map_err(|_| "剪贴板设置操作中断")?
}

pub fn clear_data(app: &AppHandle) -> AppResult<()> {
    let service = app.state::<Service>();
    let mut data = service.data.lock().unwrap();
    match std::fs::remove_file(&service.path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err("无法删除本机剪贴板历史".into()),
    }
    let _ = std::fs::remove_file(&service.meta_path);
    if data.vault.take().is_some() {
        release_unused_heap();
    }
    data.cached_key = None;
    data.meta = None;
    data.baseline = None;
    data.error.clear();
    data.shortcuts_error.clear();
    unregister_all(app, &mut data);
    app.state::<ShortcutTap>().set_clipboard(None);
    changed(app);
    Ok(())
}
