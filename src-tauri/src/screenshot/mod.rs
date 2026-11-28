mod capture;
pub(crate) mod shortcut;

pub use shortcut::{conflicts, installation_changed};

use crate::{
    models::AppResult,
    registry::{Package, Registry},
    runtime, windows, AppContext,
};
use capture::{Display, Frame, PixelRegion, MAX_PIXELS, MAX_PNG};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    borrow::Cow,
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::{
    ipc::{InvokeBody, Request, Response},
    AppHandle, Emitter, Manager, WebviewWindow,
};
use tokio::sync::oneshot;

pub const ID: &str = "screenshot";
pub const PERMISSION: &str = "native.screenshot";
pub const FEATURE: &str = "capture";
const PIN: &str = "pinned";

#[derive(Default)]
pub struct Service {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    active: Option<Session>,
    closing: bool,
    pins: BTreeMap<String, Pin>,
}

struct Session {
    id: String,
    displays: Vec<Display>,
    cursor: Option<tauri::PhysicalPosition<f64>>,
    overlays: BTreeMap<String, Overlay>,
    owner: Option<String>,
    shown: bool,
    busy: bool,
}
struct Overlay {
    frame: Arc<Frame>,
    regions: Vec<PixelRegion>,
    ready: Option<oneshot::Sender<()>>,
}
struct Pin {
    id: String,
    png: Arc<Vec<u8>>,
    ready: Option<oneshot::Sender<()>>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}
impl Rect {
    fn within(self, display: Display) -> bool {
        self.width > 0
            && self.height > 0
            && self
                .x
                .checked_add(self.width)
                .is_some_and(|end| end <= display.pixel_width)
            && self
                .y
                .checked_add(self.height)
                .is_some_and(|end| end <= display.pixel_height)
    }
}

impl State {
    fn overlay(&mut self, label: &str, id: &str) -> AppResult<&mut Session> {
        self.active
            .as_mut()
            .filter(|session| session.id == id && session.overlays.contains_key(label))
            .ok_or_else(|| "截图会话已结束或窗口不匹配".into())
    }

    fn pin(&mut self, label: &str, id: &str) -> AppResult<&mut Pin> {
        self.pins
            .get_mut(label)
            .filter(|pin| pin.id == id)
            .ok_or_else(|| "置顶截图已关闭或窗口不匹配".into())
    }

    fn begin_output(&mut self, label: &str, id: &str, rect: Rect) -> AppResult<Display> {
        let session = self.overlay(label, id)?;
        let display = session.overlays[label].frame.display;
        if session.owner.as_deref() != Some(label) || !session.shown || !rect.within(display) {
            return Err("请先在当前显示器框选有效区域".into());
        }
        if session.busy {
            return Err("截图正在处理，请稍候".into());
        }
        session.busy = true;
        Ok(display)
    }
}

pub(crate) fn authorized(package: &Package) -> bool {
    package.official
        && package.manifest.id == ID
        && package.manifest.permissions.contains(PERMISSION)
}

fn installed(app: &AppHandle) -> Option<Arc<Package>> {
    app.state::<Registry>()
        .installed(ID)
        .filter(|package| authorized(package))
}

pub async fn launch(app: &AppHandle, from_launcher: bool) -> AppResult<()> {
    let runtimes = app.state::<runtime::Runtimes>();
    let _guard = runtimes.lifecycle().lock().await;
    let package = installed(app).ok_or("请安装并启用官方截图插件")?;
    let service = app.state::<Service>();
    let id = runtime::token();
    {
        let mut state = service.state.lock().unwrap();
        if state.active.is_some() || state.closing {
            return Ok(());
        }
        state.active = Some(Session {
            id: id.clone(),
            displays: Vec::new(),
            cursor: None,
            overlays: BTreeMap::new(),
            owner: None,
            shown: false,
            busy: false,
        });
    }

    let result = open_overlays(app, package, &id, from_launcher).await;
    if result.is_err() {
        finish(app, &id).await;
    } else {
        let app = app.clone();
        tauri::async_runtime::spawn(async move { watch_topology(&app, &id).await });
    }
    result
}

async fn open_overlays(
    app: &AppHandle,
    package: Arc<Package>,
    id: &str,
    from_launcher: bool,
) -> AppResult<()> {
    if from_launcher {
        let settle = on_main(app, {
            let app = app.clone();
            move || {
                let settle = capture::dismiss_launcher(&app);
                if app
                    .get_webview_window("launcher")
                    .is_some_and(|window| window.is_visible().unwrap_or(true))
                {
                    return Err("无法隐藏启动器，请检查窗口后重试".into());
                }
                Ok(settle)
            }
        })
        .await?;
        tokio::time::sleep(settle).await;
    }

    let displays = capture::topology(app)?;
    let (frames, regions) = blocking({
        let displays = displays.clone();
        move || {
            let regions = capture::window_regions();
            Ok((capture::capture(&displays)?, regions))
        }
    })
    .await?;
    if capture::topology(app)? != displays {
        return Err("显示器布局已变化，请重试截图".into());
    }
    let cursor = on_main(app, {
        let app = app.clone();
        move || Ok(capture::cursor(&app))
    })
    .await?;
    {
        let service = app.state::<Service>();
        let mut state = service.state.lock().unwrap();
        let session = state
            .active
            .as_mut()
            .filter(|session| session.id == id)
            .ok_or("截图已取消")?;
        session.cursor = cursor;
        session.displays.clone_from(&displays);
    }
    let mut overlays = Vec::with_capacity(frames.len());
    for frame in frames {
        let display = frame.display;
        let token = runtime::token();
        let label = format!("screenshot-overlay-{token}");
        let (ready, received) = oneshot::channel();
        {
            let service = app.state::<Service>();
            let mut state = service.state.lock().unwrap();
            let session = state
                .active
                .as_mut()
                .filter(|session| session.id == id)
                .ok_or("截图已取消")?;
            session.overlays.insert(
                label.clone(),
                Overlay {
                    frame: Arc::new(frame),
                    regions: regions
                        .iter()
                        .filter_map(|&bounds| display.window_region(bounds))
                        .collect(),
                    ready: Some(ready),
                },
            );
        }
        let window = create_window(
            app,
            &label,
            token,
            package.clone(),
            FEATURE,
            display_bounds(display),
        )
        .await?;
        overlays.push((window, display, received));
    }

    tokio::time::timeout(Duration::from_secs(12), async {
        for (_, _, ready) in &mut overlays {
            ready.await.map_err(|_| "截图窗口已关闭")?;
        }
        Ok::<_, &str>(())
    })
    .await
    .map_err(|_| "截图窗口加载超时，请重试")??;

    if capture::topology(app)? != displays {
        return Err("显示器布局已变化，请重试截图".into());
    }
    {
        let service = app.state::<Service>();
        let mut state = service.state.lock().unwrap();
        state
            .active
            .as_mut()
            .filter(|session| session.id == id)
            .ok_or("截图已取消")?
            .shown = true;
    }
    let app_handle = app.clone();
    on_main(app, move || {
        let cursor = capture::cursor(&app_handle);
        let mut focus = None;
        for (window, display, _) in overlays {
            let point = cursor.and_then(|point| display.cursor_pixel(point));
            let _ = window.emit_to(window.label(), "screenshot:cursor", point);
            window
                .show()
                .map_err(|e| format!("无法显示截图遮罩：{e}"))?;
            if focus.is_none() || point.is_some() {
                focus = Some(window);
            }
        }
        if let Some(window) = focus {
            window.set_focus().map_err(|_| "无法激活截图窗口")?;
            // On WebView2, OS focus can land on the outer HWND without entering the webview.
            window
                .as_ref()
                .set_focus()
                .map_err(|_| "无法激活截图界面")?;
            let _ = window.emit_to(window.label(), "screenshot:focus", ());
        }
        Ok(())
    })
    .await?;
    let _ = app
        .state::<AppContext>()
        .local
        .lock()
        .await
        .record("screenshot/capture");
    crate::changed(app);
    Ok(())
}

fn display_bounds(display: Display) -> WindowBounds {
    WindowBounds {
        x: display.x,
        y: display.y,
        width: display.width,
        height: display.height,
    }
}

struct WindowBounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

async fn create_window(
    app: &AppHandle,
    label: &str,
    token: String,
    package: Arc<Package>,
    feature: &str,
    bounds: WindowBounds,
) -> AppResult<WebviewWindow> {
    runtime::bind_screenshot(app, label, token.clone(), package, feature);
    let window = windows::build_screenshot(app, label, &token, feature == PIN)
        .map_err(|e| format!("无法创建截图窗口：{e}"))?;
    #[cfg(windows)]
    runtime::restrict_frames(&window, &token)?;
    let overlay = feature != PIN;
    on_main(app, {
        let window = window.clone();
        move || {
            capture::place(
                &window,
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
                overlay,
            )
            .map_err(|e| format!("无法定位截图窗口：{e}"))
        }
    })
    .await?;
    Ok(window)
}

async fn watch_topology(app: &AppHandle, id: &str) {
    loop {
        tokio::time::sleep(Duration::from_millis(450)).await;
        let displays = {
            let service = app.state::<Service>();
            let state = service.state.lock().unwrap();
            let Some(session) = state.active.as_ref().filter(|session| session.id == id) else {
                return;
            };
            session.displays.clone()
        };
        if capture::topology(app).ok().as_ref() != Some(&displays) {
            finish(app, id).await;
            return;
        }
    }
}

fn destroy(app: &AppHandle, label: &str) {
    runtime::forget_window(app, label);
    if let Some(window) = app.get_webview_window(label) {
        let _ = window.destroy();
    }
}

async fn finish(app: &AppHandle, id: &str) {
    let session = {
        let service = app.state::<Service>();
        let mut state = service.state.lock().unwrap();
        if state
            .active
            .as_ref()
            .is_some_and(|session| session.id == id)
        {
            state.closing = true;
            state.active.take()
        } else {
            None
        }
    };
    if let Some(session) = session {
        let labels: Vec<_> = session.overlays.into_keys().collect();
        let handle = app.clone();
        let _ = on_main(app, move || {
            for label in labels {
                if let Some(window) = handle.get_webview_window(&label) {
                    let _ = window.hide();
                }
                destroy(&handle, &label);
            }
            Ok(())
        })
        .await;
        app.state::<Service>().state.lock().unwrap().closing = false;
    }
}

fn close_pin(app: &AppHandle, label: &str) {
    app.state::<Service>()
        .state
        .lock()
        .unwrap()
        .pins
        .remove(label);
    destroy(app, label);
}

pub fn forget_window(app: &AppHandle, label: &str) {
    if !label.starts_with("screenshot-") {
        return;
    }
    let session = {
        let service = app.state::<Service>();
        let mut state = service.state.lock().unwrap();
        state.pins.remove(label);
        state
            .active
            .as_ref()
            .filter(|session| session.overlays.contains_key(label))
            .map(|session| session.id.clone())
    };
    if let Some(session) = session {
        // Destruction of one overlay ends the entire group.
        let app_handle = app.clone();
        tauri::async_runtime::spawn(async move { finish(&app_handle, &session).await });
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SessionArg {
    session: String,
}

pub async fn request(
    app: &AppHandle,
    window: &WebviewWindow,
    operation: &str,
    args: Value,
) -> AppResult<Value> {
    let label = window.label();
    let service = app.state::<Service>();
    if operation == "info" {
        let state = service.state.lock().unwrap();
        if let Some(pin) = state.pins.get(label) {
            return Ok(json!({ "session": pin.id, "mode": PIN }));
        }
        if let Some((session, overlay)) = state.active.as_ref().and_then(|session| {
            session
                .overlays
                .get(label)
                .map(|overlay| (session, overlay))
        }) {
            return Ok(json!({
                "session": session.id,
                "mode": FEATURE,
                "display": overlay.frame.display,
                "regions": overlay.regions,
                    "cursor": session.cursor.and_then(|cursor| overlay.frame.display.cursor_pixel(cursor)),
            }));
        }
        return Err("截图窗口已关闭".into());
    }
    let SessionArg { session: id } =
        serde_json::from_value(args).map_err(|_| "截图会话参数无效")?;
    if operation == "failed" {
        let mut state = service.state.lock().unwrap();
        if state.pins.contains_key(label) {
            state.pin(label, &id)?.ready.take();
        } else {
            state
                .overlay(label, &id)?
                .overlays
                .get_mut(label)
                .and_then(|overlay| overlay.ready.take());
        }
        return Ok(Value::Null);
    }
    {
        let mut state = service.state.lock().unwrap();
        if state.pins.contains_key(label) {
            let pin = state.pin(label, &id)?;
            match operation {
                "ready" => {
                    if let Some(ready) = pin.ready.take() {
                        let _ = ready.send(());
                    }
                    return Ok(Value::Null);
                }
                "close" | "drag" => {}
                _ => return Err("置顶窗口不支持此截图操作".into()),
            }
        } else {
            let session = state.overlay(label, &id)?;
            match operation {
                "ready" => {
                    if let Some(ready) = session
                        .overlays
                        .get_mut(label)
                        .and_then(|overlay| overlay.ready.take())
                    {
                        let _ = ready.send(());
                    }
                    return Ok(Value::Null);
                }
                "claim" if session.shown && !session.busy => {
                    if let Some(owner) = &session.owner {
                        if owner == label {
                            return Ok(Value::Null);
                        }
                        if let Some(owner) = app.get_webview_window(owner) {
                            let _ = owner.set_focus();
                        }
                        return Err("请在当前选区所在的显示器继续截图".into());
                    }
                    session.owner = Some(label.to_owned());
                    notify_other_overlays(app, session, label, true);
                    return Ok(Value::Null);
                }
                "release" if !session.busy && session.owner.as_deref() == Some(label) => {
                    session.owner = None;
                    notify_other_overlays(app, session, label, false);
                    return Ok(Value::Null);
                }
                "cancel" if !session.busy => {
                    if let Some(owner) = session
                        .owner
                        .as_ref()
                        .filter(|owner| owner.as_str() != label)
                    {
                        if let Some(owner) = app.get_webview_window(owner) {
                            let _ = owner.set_focus();
                        }
                        return Ok(Value::Null);
                    }
                }
                _ => return Err("当前状态不支持此截图操作".into()),
            }
        }
    }
    match operation {
        "close" => close_pin(app, label),
        "cancel" => finish(app, &id).await,
        "drag" => {
            on_main(app, {
                let window = window.clone();
                move || capture::start_dragging(&window).map_err(|_| "无法拖动置顶截图".into())
            })
            .await?
        }
        _ => unreachable!(),
    }
    Ok(Value::Null)
}

fn notify_other_overlays(app: &AppHandle, session: &Session, owner: &str, busy: bool) {
    for label in session
        .overlays
        .keys()
        .filter(|label| label.as_str() != owner)
    {
        let _ = app.emit_to(label, "screenshot:selection-lock", busy);
    }
}

#[tauri::command]
pub fn screenshot_read(
    app: AppHandle,
    window: WebviewWindow,
    session: String,
) -> AppResult<Response> {
    runtime::require_screenshot(&app, window.label())?;
    let service = app.state::<Service>();
    let mut state = service.state.lock().unwrap();
    let label = window.label();
    let png = if state.pins.contains_key(label) {
        let png = Arc::clone(&state.pin(label, &session)?.png);
        drop(state);
        png.as_ref().clone()
    } else {
        let frame = Arc::clone(&state.overlay(label, &session)?.overlays[label].frame);
        drop(state);
        frame.png.clone()
    };
    Ok(Response::new(png))
}

fn atomic_write(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::other("保存路径无效"))?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.persist(path)?;
    Ok(())
}

fn decode(png: &[u8], rect: Rect) -> AppResult<image::RgbaImage> {
    use image::{codecs::png::PngDecoder, ImageDecoder, Limits};
    let mut decoder =
        PngDecoder::new(std::io::Cursor::new(png)).map_err(|_| "截图成品不是有效的 PNG 图像")?;
    if decoder.dimensions() != (rect.width, rect.height)
        || u64::from(rect.width) * u64::from(rect.height) > MAX_PIXELS
    {
        return Err("截图成品尺寸与选区不匹配".into());
    }
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_PIXELS * 8);
    decoder
        .set_limits(limits)
        .map_err(|_| "截图成品超过大小上限")?;
    image::DynamicImage::from_decoder(decoder)
        .map(|image| image.into_rgba8())
        .map_err(|_| "无法解码 PNG 成品，请重试")
        .map_err(str::to_owned)
}

#[tauri::command]
pub async fn screenshot_submit(
    app: AppHandle,
    window: WebviewWindow,
    request: Request<'_>,
) -> AppResult<bool> {
    let package = runtime::require_screenshot(&app, window.label())?;
    let header = |key| {
        request
            .headers()
            .get(key)
            .and_then(|value| value.to_str().ok())
            .ok_or("截图请求参数无效")
    };
    let operation = header("worktool-screenshot-operation")?.to_owned();
    if !matches!(operation.as_str(), "copy" | "save" | "pin") {
        return Err("截图输出操作无效".into());
    }
    let id = header("worktool-screenshot-session")?.to_owned();
    let rect: Rect =
        serde_json::from_str(header("worktool-screenshot-rect")?).map_err(|_| "截图选区无效")?;
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("截图成品须以二进制 PNG 提交".into());
    };
    if bytes.is_empty() || bytes.len() > MAX_PNG {
        return Err("截图文件大小超出允许范围".into());
    }
    let service = app.state::<Service>();
    let display = service
        .state
        .lock()
        .unwrap()
        .begin_output(window.label(), &id, rect)?;
    let png = bytes.clone();
    let result = async {
        let (png, image) = blocking(move || {
            let image = decode(&png, rect)?;
            Ok((png, image))
        })
        .await?;
        let valid = || {
            let mut state = service.state.lock().unwrap();
            state.overlay(window.label(), &id).map(|_| ())
        };
        valid()?;
        match operation.as_str() {
            "copy" => {
                blocking(move || {
                    let mut clipboard =
                        arboard::Clipboard::new().map_err(|_| "无法打开系统剪贴板，请重试")?;
                    clipboard
                        .set_image(arboard::ImageData {
                            width: rect.width as usize,
                            height: rect.height as usize,
                            bytes: Cow::Owned(image.into_raw()),
                        })
                        .map_err(|_| "无法写入系统剪贴板，请重试".into())
                })
                .await?;
            }
            "save" => {
                drop(image);
                let name = chrono::Local::now()
                    .format("Screenshot_%Y%m%d_%H%M%S.png")
                    .to_string();
                let file = rfd::AsyncFileDialog::new()
                    .set_parent(&window)
                    .set_title("保存截图")
                    .add_filter("PNG 图像", &["png"])
                    .set_file_name(name)
                    .save_file()
                    .await;
                let _ = window.set_focus();
                let Some(file) = file else { return Ok(false) };
                valid()?;
                let path = file.path().to_owned();
                blocking(move || {
                    atomic_write(&path, &png)
                        .map_err(|_| "无法保存 PNG 文件，请检查文件权限后重试".into())
                })
                .await?;
            }
            "pin" => {
                drop(image);
                let pin = open_pin(&app, package, display, rect, png).await?;
                if valid().is_err() {
                    close_pin(&app, &pin);
                    return Err("截图会话已结束".into());
                }
            }
            _ => unreachable!(),
        }
        finish(&app, &id).await;
        Ok(true)
    }
    .await;
    if let Ok(session) = service.state.lock().unwrap().overlay(window.label(), &id) {
        session.busy = false;
    }
    result
}

fn pin_bounds(display: Display, rect: Rect) -> WindowBounds {
    let ratio_x = display.width / f64::from(display.pixel_width);
    let ratio_y = display.height / f64::from(display.pixel_height);
    let width = f64::from(rect.width) * ratio_x;
    let height = f64::from(rect.height) * ratio_y;
    // Keep very small crops draggable and leave room for the close button.
    let scale = (64.0 * if cfg!(windows) { display.scale } else { 1.0 } / width.min(height))
        .max(1.0)
        .min((display.width * 0.85 / width).min(display.height * 0.85 / height));
    let (width, height) = (width * scale, height * scale);
    WindowBounds {
        x: display.x + (f64::from(rect.x) * ratio_x + 12.0).min(display.width - width),
        y: display.y + (f64::from(rect.y) * ratio_y + 12.0).min(display.height - height),
        width,
        height,
    }
}

async fn open_pin(
    app: &AppHandle,
    package: Arc<Package>,
    display: Display,
    rect: Rect,
    png: Vec<u8>,
) -> AppResult<String> {
    let token = runtime::token();
    let label = format!("screenshot-pin-{token}");
    let (ready, received) = oneshot::channel();
    let service = app.state::<Service>();
    service.state.lock().unwrap().pins.insert(
        label.clone(),
        Pin {
            id: runtime::token(),
            png: Arc::new(png),
            ready: Some(ready),
        },
    );
    let result = async {
        let window =
            create_window(app, &label, token, package, PIN, pin_bounds(display, rect)).await?;
        tokio::time::timeout(Duration::from_secs(10), received)
            .await
            .map_err(|_| "置顶截图加载超时，请重试")?
            .map_err(|_| "置顶截图窗口已关闭")?;
        window.show().map_err(|_| "无法显示置顶截图，请重试".into())
    }
    .await;
    if result.is_err() {
        close_pin(app, &label);
    }
    result.map(|()| label)
}

async fn blocking<T: Send + 'static>(
    task: impl FnOnce() -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|_| "截图处理失败，请重试")?
}

async fn on_main<T: Send + 'static>(
    app: &AppHandle,
    task: impl FnOnce() -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    let (send, receive) = oneshot::channel();
    app.run_on_main_thread(move || {
        let _ = send.send(task());
    })
    .map_err(|_| "无法访问截图窗口")?;
    receive.await.map_err(|_| "截图窗口已关闭")?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display() -> Display {
        Display {
            id: 1,
            x: -1280.0,
            y: 0.0,
            width: 1280.0,
            height: 720.0,
            scale: 1.5,
            pixel_width: 1920,
            pixel_height: 1080,
        }
    }

    #[test]
    fn overlay_requests_require_window_and_live_session() {
        let mut state = State {
            active: Some(Session {
                id: "active".into(),
                displays: vec![display()],
                cursor: None,
                owner: Some("overlay-a".into()),
                shown: true,
                busy: false,
                overlays: BTreeMap::from([(
                    "overlay-a".into(),
                    Overlay {
                        frame: Arc::new(Frame {
                            display: display(),
                            png: vec![1],
                        }),
                        regions: Vec::new(),
                        ready: None,
                    },
                )]),
            }),
            ..State::default()
        };
        assert!(state.overlay("overlay-a", "active").is_ok());
        assert!(state.overlay("other-plugin", "active").is_err());
        assert!(state.overlay("overlay-a", "previous").is_err());
        let rect = Rect {
            x: 1919,
            y: 1079,
            width: 1,
            height: 1,
        };
        assert!(state
            .begin_output("overlay-a", "active", Rect { width: 2, ..rect })
            .is_err());
        assert!(state.begin_output("overlay-a", "active", rect).is_ok());
        assert!(state.begin_output("overlay-a", "active", rect).is_err());
        state.active.take();
        assert!(state.overlay("overlay-a", "active").is_err());
    }

    #[test]
    fn pin_only_reads_its_own_composed_image() {
        let mut state = State::default();
        state.pins.insert(
            "pin-a".into(),
            Pin {
                id: "a".into(),
                png: Arc::new(vec![1]),
                ready: None,
            },
        );
        state.pins.insert(
            "pin-b".into(),
            Pin {
                id: "b".into(),
                png: Arc::new(vec![2]),
                ready: None,
            },
        );
        assert_eq!(state.pin("pin-a", "a").unwrap().png.as_slice(), &[1]);
        assert_eq!(state.pin("pin-b", "b").unwrap().png.as_slice(), &[2]);
        assert!(state.pin("pin-a", "b").is_err());
        assert!(state.pin("overlay-a", "a").is_err());
        state.pins.remove("pin-a");
        assert!(state.pin("pin-a", "a").is_err());
    }
}
