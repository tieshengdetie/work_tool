use crate::{
    changed, commands,
    models::AppResult,
    registry::{trim_image_url, InputRule, Package, Registry},
    windows, AppContext,
};
use rand::{distributions::Alphanumeric, Rng};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};
use tauri::{
    http::{Request, Response},
    AppHandle, Emitter, Manager, State, UriSchemeContext, WebviewWindow,
};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tokio::sync::oneshot;

pub fn is_floating_clipboard(app: &AppHandle, label: &str) -> bool {
    app.state::<Runtimes>().instances.lock().unwrap().get(label).is_some_and(|item| {
        item.floating_clipboard
    })
}

pub fn is_clipboard_window(app: &AppHandle, label: &str) -> bool {
    app.state::<Runtimes>().instances.lock().unwrap().get(label).is_some_and(|item| {
        item.package.manifest.id == crate::clipboard::ID
    })
}

pub fn accepts_workspace_paste(runtimes: &Runtimes, label: &str) -> bool {
    runtimes.instances.lock().unwrap().get(label).is_some_and(|item| {
        item.package.official && item.package.manifest.id != crate::clipboard::ID
    })
}

struct Instance {
    package: Arc<Package>,
    feature: String,
    input: Option<String>,
    token: String,
    detached: bool,
    pinned: bool,
    floating_clipboard: bool,
    dirty: bool,
    from_input: bool,
    shell_ready: Option<oneshot::Sender<()>>,
}
#[derive(Default)]
pub struct Runtimes {
    instances: Mutex<BTreeMap<String, Instance>>,
    lifecycle: tokio::sync::Mutex<()>,
}
impl Runtimes {
    pub(crate) fn lifecycle(&self) -> &tokio::sync::Mutex<()> {
        &self.lifecycle
    }
    pub fn count(&self, id: &str) -> usize {
        self.instances
            .lock()
            .unwrap()
            .values()
            .filter(|item| item.package.manifest.id == id)
            .count()
    }
    pub fn is_plugin(&self, label: &str, id: &str) -> bool {
        self.instances
            .lock()
            .unwrap()
            .get(label)
            .is_some_and(|item| item.package.manifest.id == id)
    }
    pub async fn prevent_mutation(&self, id: &str) -> AppResult<tokio::sync::MutexGuard<'_, ()>> {
        let guard = self.lifecycle.lock().await;
        if self.count(id) != 0 {
            return Err("请先关闭插件的工作区，保留需要的内容后重试".into());
        }
        Ok(guard)
    }
}

pub async fn launch(
    app: &AppHandle,
    id: String,
    feature: Option<String>,
    input: Option<String>,
    detached: bool,
    target: Option<crate::clipboard::PasteTarget>,
) -> AppResult<()> {
    launch_workspace(
        app,
        LaunchTarget::Feature { id, feature, input },
        detached,
        target,
    )
    .await
}

enum LaunchTarget {
    Feature {
        id: String,
        feature: Option<String>,
        input: Option<String>,
    },
    JsonEditor(String),
}

async fn launch_workspace(
    app: &AppHandle,
    launch: LaunchTarget,
    detached: bool,
    target: Option<crate::clipboard::PasteTarget>,
) -> AppResult<()> {
    let (id, feature, input, json_editor) = match launch {
        LaunchTarget::Feature { id, feature, input } => (id, feature, input, false),
        LaunchTarget::JsonEditor(text) => ("json-tools".into(), Some("editor".into()), Some(text), true),
    };
    let runtimes = app.state::<Runtimes>();
    let _lifecycle = runtimes.lifecycle.lock().await;
    let package = app
        .state::<Registry>()
        .installed(&id)
        .filter(|package| !json_editor || package.official)
        .ok_or(if json_editor {
            "请在插件中心安装并启用 JSON 工具"
        } else {
            "请先安装并启用插件"
        })?;
    let feature = match feature {
        Some(id) => package
            .manifest
            .features
            .iter()
            .find(|f| f.id == id)
            .ok_or("功能入口不存在")?,
        None => &package.manifest.features[0],
    };
    let is_clipboard = id == crate::clipboard::ID;
    let floating_clipboard = is_clipboard && feature.id == crate::clipboard::FLOAT;
    let detached = detached || floating_clipboard;
    // An explicit editor launch can open a query result larger than the launcher's input match limit.
    if let Some(text) = input.as_ref().filter(|_| !json_editor) {
        if !feature
            .input
            .as_ref()
            .is_some_and(|rule| rule.matches(text))
        {
            return Err("输入内容或大小不符合此功能的匹配规则".into());
        }
    }
    let input = if matches!(feature.input, Some(InputRule::ImageUrl { .. })) {
        input.map(|text| trim_image_url(&text).to_owned())
    } else {
        input
    };
    let key = format!("{id}/{}", feature.id);
    let previous = if input.is_none() {
        runtimes
            .instances
            .lock()
            .unwrap()
            .iter()
            .find(|(_, instance)| {
                Arc::ptr_eq(&instance.package, &package)
                    && (is_clipboard || instance.feature == feature.id)
                    && !instance.from_input
            })
            .map(|(label, _)| label.clone())
    } else {
        None
    };
    if let Some(window) = previous.and_then(|label| app.get_webview_window(&label)) {
        if is_clipboard {
            crate::clipboard::bind_target(&window, target);
            if is_floating_clipboard(app, window.label()) != floating_clipboard {
                let _ = window.unmaximize();
                clipboard_window_mode(&window, &runtimes, floating_clipboard, detached)
                    .map_err(|error| error.to_string())?;
            } else if detached && !floating_clipboard {
                configure_detach(&window, &runtimes)?;
            }
        } else if detached {
            configure_detach(&window, &runtimes)?;
        }
        show_workspace(&window, floating_clipboard).await?;
        if id == crate::models::QUESTION_PLUGIN_ID {
            let _ = app.emit_to(
                tauri::EventTarget::webview_window(window.label()),
                "runtime:reopened",
                (),
            );
        }
        let _ = commands::record(app.clone(), window, app.state(), key).await;
        return Ok(());
    }
    let token = token();
    let label = format!("plugin-{token}");
    let title = format!("{} · WorkTool", if floating_clipboard { &feature.name } else { &package.manifest.name });
    let (shell_ready, shell_rendered) = oneshot::channel();
    runtimes.instances.lock().unwrap().insert(
        label.clone(),
        Instance {
            feature: if is_clipboard { crate::clipboard::MAIN.to_owned() } else { feature.id.clone() },
            package,
            from_input: input.is_some(),
            input,
            token: token.clone(),
            detached,
            pinned: floating_clipboard,
            floating_clipboard,
            dirty: false,
            shell_ready: Some(shell_ready),
        },
    );
    let result = (|| {
        let window =
            windows::build(app, &label, "view=plugin", false).map_err(|e| e.to_string())?;
        #[cfg(windows)]
        if let Err(error) = restrict_frames(&window, &token) {
            let _ = window.destroy();
            return Err(error);
        }
        let setup = if is_clipboard {
            clipboard_window_mode(&window, &runtimes, floating_clipboard, detached)
        } else {
            window.set_title(&title)
                .and_then(|_| window.set_decorations(detached))
                .and_then(|_| window.set_skip_taskbar(!detached))
                .and_then(|_| window.center())
        };
        if let Err(error) = setup {
            let _ = window.destroy();
            return Err(error.to_string());
        }
        Ok(window)
    })();
    let window = match result {
        Ok(window) => window,
        Err(error) => {
            runtimes.instances.lock().unwrap().remove(&label);
            return Err(error);
        }
    };
    if is_clipboard { crate::clipboard::bind_target(&window, target); }
    let show = async {
        tokio::time::timeout(std::time::Duration::from_secs(8), shell_rendered)
            .await
            .map_err(|_| "插件窗口加载超时，请重试")?
            .map_err(|_| "插件窗口已关闭")?;
        show_workspace(&window, floating_clipboard).await
    };
    if let Err(error) = show.await {
        runtimes.instances.lock().unwrap().remove(&label);
        let _ = window.destroy();
        return Err(error);
    }
    if commands::record(app.clone(), window, app.state(), key)
        .await
        .is_err()
    {
        changed(app);
    }
    Ok(())
}

fn clipboard_window_mode(window: &WebviewWindow, runtimes: &Runtimes, floating: bool, detached: bool) -> tauri::Result<()> {
    window.set_title(if floating { "悬浮剪贴板 · WorkTool" } else { "剪贴板 · WorkTool" })?;
    window.set_decorations(detached)?;
    window.set_skip_taskbar(!detached || floating)?;
    window.set_always_on_top(floating)?;
    if let Some(item) = runtimes.instances.lock().unwrap().get_mut(window.label()) {
        item.floating_clipboard = floating;
        item.detached = detached;
        item.pinned = floating;
    }
    if floating {
        window.set_min_size(Some(tauri::LogicalSize::new(340.0, 400.0)))?;
    } else {
        window.set_min_size(Some(tauri::LogicalSize::new(480.0, 400.0)))?;
        window.set_size(tauri::LogicalSize::new(850.0, 605.0))?;
        window.center()?;
    }
    let _ = window.emit("runtime:clipboard-mode", json!({ "detached": detached, "pinned": floating }));
    Ok(())
}

async fn show_workspace(window: &WebviewWindow, floating_clipboard: bool) -> AppResult<()> {
    if !floating_clipboard {
        let _ = window.unminimize();
        return window.show().and_then(|_| window.set_focus()).map_err(|error| error.to_string());
    }
    let (sender, receiver) = oneshot::channel();
    let floating = window.clone();
    window.run_on_main_thread(move || {
        let _ = sender.send(show_floating_clipboard(&floating));
    }).map_err(|error| error.to_string())?;
    receiver.await.map_err(|_| "无法显示悬浮剪贴板")?.map_err(|error| error.to_string())
}

fn show_floating_clipboard(window: &WebviewWindow) -> tauri::Result<()> {
    let app = window.app_handle();
    let worktool_focused = app.webview_windows().values()
        .any(|item| item.is_focused().unwrap_or(false));
    window.unminimize()?;
    window.unmaximize()?;
    crate::clipboard::position_floating(window)?;
    window.set_always_on_top(true)?;
    if worktool_focused {
        window.show()?;
        window.set_focus()?;
    } else {
        window.set_focusable(false)?;
        let shown = window.show();
        let focusable = window.set_focusable(true);
        shown.and(focusable)?;
    }
    #[cfg(windows)]
    {
        use ::windows::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        };
        // Setting an already topmost window to topmost again through Tao leaves its z-order intact.
        unsafe {
            SetWindowPos(window.hwnd()?, Some(HWND_TOPMOST), 0, 0, 0, 0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE)
        }.map_err(std::io::Error::other)?;
    }
    let runtimes = app.state::<Runtimes>();
    if let Some(item) = runtimes.instances.lock().unwrap().get_mut(window.label()) {
        if !item.pinned {
            item.pinned = true;
            let _ = window.emit("runtime:clipboard-mode", json!({ "detached": item.detached, "pinned": true }));
        }
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) fn restrict_frames(window: &WebviewWindow, token: &str) -> AppResult<()> {
    use webview2_com::{take_pwstr, NavigationStartingEventHandler};
    let expected = format!("http://wtplugin.localhost/{token}/index.html");
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    window
        .with_webview(move |platform| {
            // WebView2's top-level NavigationStarting does not cover nested frames.
            let result = unsafe {
                platform.controller().CoreWebView2().and_then(|webview| {
                    let handler =
                        NavigationStartingEventHandler::create(Box::new(move |_, args| {
                            if let Some(args) = args {
                                let mut uri = windows_core::PWSTR::null();
                                args.Uri(&mut uri)?;
                                let uri = take_pwstr(uri);
                                args.SetCancel(uri != expected && uri != "about:blank")?;
                            }
                            Ok(())
                        }));
                    webview.add_FrameNavigationStarting(&handler, &mut 0)
                })
            };
            let _ = sender.send(result.map_err(|error| error.to_string()));
        })
        .map_err(|error| error.to_string())?;
    receiver
        .recv_timeout(std::time::Duration::from_secs(3))
        .map_err(|_| "无法初始化 WebView2 页面隔离")?
}

pub(crate) fn token() -> String {
    rand::thread_rng().sample_iter(Alphanumeric).take(40).map(char::from).collect()
}

pub(crate) fn bind_screenshot(app: &AppHandle, label: &str, token: String, package: Arc<Package>, feature: &str) {
    app.state::<Runtimes>().instances.lock().unwrap().insert(label.into(), Instance {
        package, feature: feature.into(), token, input: None, detached: true,
        pinned: true, floating_clipboard: false, dirty: false, from_input: false, shell_ready: None,
    });
}

pub(crate) fn require_screenshot(app: &AppHandle, label: &str) -> AppResult<Arc<Package>> {
    app.state::<Runtimes>().instances.lock().unwrap().get(label)
        .filter(|item| crate::screenshot::authorized(&item.package))
        .map(|item| item.package.clone())
        .ok_or_else(|| "当前窗口无权访问截图".into())
}

pub fn forget_window(app: &AppHandle, label: &str) {
    let instance = app
        .state::<Runtimes>()
        .instances
        .lock()
        .unwrap()
        .remove(label);
    if let Some(instance) = instance {
        changed(app);
        if instance.package.has_worker() {
            let app = app.clone();
            let id = instance.package.manifest.id.clone();
            tauri::async_runtime::spawn(async move {
                let runtimes = app.state::<Runtimes>();
                let _guard = runtimes.lifecycle.lock().await;
                if runtimes.count(&id) == 0 {
                    app.state::<crate::worker::Workers>().stop(&id).await;
                }
            });
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Initialization {
    manifest: crate::registry::Manifest,
    icon_url: String,
    feature: String,
    input: Option<String>,
    url: String,
    detached: bool,
    pinned: bool,
}
#[tauri::command]
pub fn runtime_initialize(
    window: WebviewWindow,
    runtimes: State<'_, Runtimes>,
) -> AppResult<Initialization> {
    let mut instances = runtimes.instances.lock().unwrap();
    let item = instances
        .get_mut(window.label())
        .ok_or("插件工作区已关闭")?;
    let origin = if cfg!(windows) {
        "http://wtplugin.localhost"
    } else {
        "wtplugin://localhost"
    };
    Ok(Initialization {
        icon_url: item.package.icon_url(),
        manifest: item.package.manifest.clone(),
        feature: item.feature.clone(),
        input: item.input.take(),
        detached: item.detached,
        pinned: item.pinned,
        url: format!("{origin}/{}/index.html", item.token),
    })
}
fn configure_detach(window: &WebviewWindow, runtimes: &Runtimes) -> AppResult<()> {
    window.set_decorations(true).map_err(|e| e.to_string())?;
    window.set_skip_taskbar(false).map_err(|e| e.to_string())?;
    if let Some(item) = runtimes.instances.lock().unwrap().get_mut(window.label()) {
        item.detached = true;
    }
    use tauri::Emitter;
    let _ = window.emit("runtime:detached", ());
    Ok(())
}
#[tauri::command]
pub async fn runtime_window(
    app: AppHandle,
    window: WebviewWindow,
    action: String,
) -> AppResult<()> {
    let runtimes = app.state::<Runtimes>();
    if action == "shell-ready" {
        let mut instances = runtimes.instances.lock().unwrap();
        let state = instances
            .get_mut(window.label())
            .ok_or("插件工作区已关闭")?;
        if let Some(ready) = state.shell_ready.take() {
            let _ = ready.send(());
        }
        return Ok(());
    }
    let (dirty, pinned, detached) = {
        let instances = runtimes.instances.lock().unwrap();
        let state = instances.get(window.label()).ok_or("插件工作区已关闭")?;
        (state.dirty, state.pinned, state.detached)
    };
    match action.as_str() {
        "detach" => configure_detach(&window, &runtimes),
        "pin" => {
            window
                .set_always_on_top(!pinned)
                .map_err(|e| e.to_string())?;
            if let Some(state) = runtimes.instances.lock().unwrap().get_mut(window.label()) {
                state.pinned = !pinned;
            }
            Ok(())
        }
        "back" => {
            window.hide().map_err(|e| e.to_string())?;
            windows::show_launcher(&app);
            Ok(())
        }
        "close" => window.close().map_err(|e| e.to_string()),
        "destroy-confirmed" => window.destroy().map_err(|e| e.to_string()),
        "destroy-clean" if !dirty => window.destroy().map_err(|e| e.to_string()),
        "toggle-maximize" if !detached => {
            configure_detach(&window, &runtimes)?;
            window.maximize().map_err(|e| e.to_string())
        }
        "toggle-maximize" => {
            let maximized = window.is_maximized().map_err(|e| e.to_string())?;
            if maximized {
                window.unmaximize()
            } else {
                window.maximize()
            }
            .map_err(|e| e.to_string())
        }
        "minimize" => window.minimize().map_err(|e| e.to_string()),
        _ => Err("工作区当前不支持此操作".into()),
    }
}

pub fn protocol(
    context: UriSchemeContext<'_, tauri::Wry>,
    request: Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    let mut parts = request.uri().path().trim_start_matches('/').split('/');
    let token = parts.next().unwrap_or_default();
    let filename = parts.next().unwrap_or_default();
    let response = Response::builder()
        .header("Cache-Control", "no-store")
        .header("Referrer-Policy", "no-referrer")
        .header("X-Content-Type-Options", "nosniff");
    let runtimes = context.app_handle().state::<Runtimes>();
    let instances = runtimes.instances.lock().unwrap();
    if let Some(item) = instances
        .get(context.webview_label())
        .filter(|item| item.token == token && parts.next().is_none() && request.method() == "GET")
    {
        let package = &item.package;
        if filename == "index.html" {
            use base64::{engine::general_purpose::STANDARD, Engine};
            use sha2::{Digest, Sha256};
            let Ok((raw_script, raw_style)) = package.web_assets() else {
                return response.status(500).body(Vec::new()).unwrap();
            };
            // Avoid loading script or style subresources from an opaque iframe origin.
            let script = raw_script
                .replace("\r\n", "\n")
                .replace('\r', "\n");
            let script = escape_html_end(&script, "script");
            let script = if package.official && !matches!(package.manifest.id.as_str(), crate::clipboard::ID | crate::screenshot::ID) {
                format!("{}\n{script}", include_str!("workspace-double-tap.js"))
            } else {
                script
            };
            let script = format!("{}\n{script}", include_str!("workspace-escape.js"));
            let style = escape_html_end(&raw_style, "style");
            let hash = STANDARD.encode(Sha256::digest(script.as_bytes()));
            let images = if package.manifest.permissions.contains("images.remote") {
                " https: http:"
            } else {
                ""
            };
            return response.header("Content-Type", "text/html; charset=utf-8")
                .header("Content-Security-Policy", format!("default-src 'none'; script-src 'sha256-{hash}'; style-src 'unsafe-inline'; img-src data: blob:{images}; media-src data: blob:; connect-src 'none'; object-src 'none'; child-src 'none'; base-uri 'none'; form-action 'none'"))
                .body(format!("<!doctype html><html lang=zh-CN><meta charset=utf-8><meta name=viewport content='width=device-width,initial-scale=1'><style>{style}</style><div id=app></div><script>{script}</script></html>").into_bytes()).unwrap();
        }
    }
    response.status(404).body(Vec::new()).unwrap()
}

fn escape_html_end(value: &str, tag: &str) -> String {
    let needle = format!("</{tag}");
    let mut result = String::with_capacity(value.len());
    let mut cursor = 0;
    for (index, _) in value.to_ascii_lowercase().match_indices(&needle) {
        result.push_str(&value[cursor..index + 1]);
        result.push('\\');
        cursor = index + 1;
    }
    result.push_str(&value[cursor..]);
    result
}

fn arg<T: DeserializeOwned>(args: &Value, key: &str) -> AppResult<T> {
    serde_json::from_value(args.get(key).cloned().unwrap_or(Value::Null))
        .map_err(|_| format!("参数无效：{key}"))
}
fn encode(value: AppResult<impl Serialize>) -> AppResult<Value> {
    serde_json::to_value(value?).map_err(|_| "无法编码插件响应".into())
}
fn require(package: &Package, permission: &str) -> AppResult<()> {
    if package.manifest.permissions.contains(permission) {
        Ok(())
    } else {
        Err(format!("插件未获授权：{permission}"))
    }
}
#[tauri::command]
pub async fn runtime_request(
    app: AppHandle,
    window: WebviewWindow,
    operation: String,
    args: Value,
) -> AppResult<Value> {
    let runtimes = app.state::<Runtimes>();
    let package = runtimes
        .instances
        .lock()
        .unwrap()
        .get(window.label())
        .map(|item| item.package.clone())
        .ok_or("插件工作区已关闭")?;
    let id = package.manifest.id.clone();
    let context = app.state::<AppContext>();
    match operation.as_str() {
        "storage.get" => {
            require(&package, "storage")?;
            commands::plugin_get(window, context, id, arg(&args, "key")?).await
        }
        "storage.set" => {
            require(&package, "storage")?;
            encode(
                commands::plugin_set(
                    app.clone(),
                    window,
                    context,
                    id,
                    arg(&args, "key")?,
                    arg(&args, "value")?,
                )
                .await,
            )
        }
        "storage.compareAndSet" => {
            require(&package, "storage")?;
            let key: String = arg(&args, "key")?;
            crate::models::validate_storage_key(&key)?;
            let expected: Value = arg(&args, "expected")?;
            let value: Value = arg(&args, "value")?;
            if value.to_string().len() > crate::registry::MAX_INPUT
                || expected.to_string().len() > crate::registry::MAX_INPUT
            {
                return Err("单条插件数据不能超过 1 MB".into());
            }
            let _guard = context.mutation.lock().await;
            let mut local = context.local.lock().await;
            let success = if local.plugin_get(&id, &key) == expected {
                local.plugin_set(&id, &key, value)?;
                true
            } else {
                false
            };
            if success {
                changed(&app);
            }
            Ok(json!(success))
        }
        "files.pickText" => {
            require(&package, "files.readText")?;
            let Some(file) = rfd::AsyncFileDialog::new()
                .set_parent(&window)
                .set_title("选择文本文件")
                .pick_file()
                .await
            else {
                return Ok(Value::Null);
            };
            let path = file.path().to_owned();
            tauri::async_runtime::spawn_blocking(move || {
                use std::io::Read;
                let filename = path
                    .file_name()
                    .and_then(|value| value.to_str())
                    .unwrap_or("文件")
                    .to_owned();
                let file = std::fs::File::open(path).map_err(|_| "无法读取文件")?;
                let mut text = String::new();
                file.take(crate::registry::MAX_INPUT as u64 + 1)
                    .read_to_string(&mut text)
                    .map_err(|_| "文件不是有效的 UTF-8 文本")?;
                if text.len() > crate::registry::MAX_INPUT {
                    return Err("文件内容超过 1 MB".into());
                }
                Ok(json!({ "name": filename, "text": text }))
            })
            .await
            .map_err(|_| "读取文件失败")?
        }
        "clipboard.read" => {
            require(&package, "clipboard.read")?;
            let value = app
                .clipboard()
                .read_text()
                .map_err(|_| "无法读取剪贴板，请手动粘贴内容")?;
            if value.len() > crate::registry::MAX_INPUT {
                return Err("剪贴板内容超过 1 MB".into());
            }
            Ok(json!(value))
        }
        "clipboard.write" => {
            require(&package, "clipboard.write")?;
            let text: String = arg(&args, "text")?;
            if text.len() > crate::registry::MAX_INPUT {
                return Err("剪贴板内容超过 1 MB".into());
            }
            encode(
                app.clipboard()
                    .write_text(text)
                    .map_err(|_| "无法写入剪贴板".into()),
            )
        }
        "worker.call" => {
            require(&package, "worker")?;
            let method: String = arg(&args, "method")?;
            if !crate::registry::valid_id(&method) {
                return Err("无效的工作进程方法名".into());
            }
            app.state::<crate::worker::Workers>()
                .execute(&package, &method, arg(&args, "input")?)
                .await
        }
        "workspace.activity" => Ok(json!(windows::window_activity(window))),
        "workspace.clipboard-tap" => {
            if package.official && package.manifest.id != crate::clipboard::ID
                && window.is_focused().unwrap_or(false)
            {
                crate::clipboard::dispatch_double_tap(&app, Some((arg(&args, "key")?, window)));
            }
            Ok(Value::Null)
        }
        "workspace.clipboard-paste-result" => {
            crate::clipboard::finish_workspace_paste(&app, window.label(), arg(&args, "id")?, arg(&args, "applied")?);
            Ok(Value::Null)
        }
        "workspace.dirty" => {
            let mut instances = runtimes.instances.lock().unwrap();
            instances
                .get_mut(window.label())
                .ok_or("工作区已关闭")?
                .dirty = arg(&args, "dirty")?;
            Ok(Value::Null)
        }
        "workspace.back" => encode(runtime_window(app.clone(), window, "back".into()).await),
        "workspace.detach" => encode(runtime_window(app.clone(), window, "detach".into()).await),
        "workspace.openJson" => {
            if !package.official || id != crate::models::QUESTION_PLUGIN_ID {
                return Err("当前插件无权打开查询结果 JSON".into());
            }
            require(&package, "native.question")?;
            let text = arg(&args, "text")?;
            encode(launch_workspace(&app, LaunchTarget::JsonEditor(text), false, None).await)
        }
        operation if operation.starts_with("native.") => {
            native(&package, app.clone(), window, operation, args).await
        }
        _ => Err("SDK 不支持此操作".into()),
    }
}

async fn native(
    package: &Package,
    app: AppHandle,
    window: WebviewWindow,
    operation: &str,
    args: Value,
) -> AppResult<Value> {
    match operation {
        operation if operation.starts_with("native.screenshot.") => {
            if !crate::screenshot::authorized(package) {
                return Err("当前插件无权访问截图".into());
            }
            crate::screenshot::request(&app, &window, &operation["native.screenshot.".len()..], args).await
        }
        operation if operation.starts_with("native.vocab.") => {
            crate::vocab::request(package, &app, &window, &operation["native.vocab.".len()..], args).await
        }
        operation if operation.starts_with("native.clipboard.") => {
            if !package.official || package.manifest.id != crate::clipboard::ID {
                return Err("当前插件无权访问剪贴板历史".into());
            }
            require(package, "native.clipboard")?;
            crate::clipboard::request(&app, window, &operation["native.clipboard.".len()..], args).await
        }
        operation if operation.starts_with("native.authenticator_") => {
            require(package, "native.authenticator")?;
            if package.manifest.id != "authenticator" {
                return Err("当前插件无法访问验证器保险库".into());
            }
            crate::authenticator_commands::request(package, &app, &window, &operation[7..], args)
                .await
        }
        operation if package.manifest.id == "question-lookup" => {
            require(package, "native.question")?;
            crate::question_host::request(package, &app, &window, &operation[7..], args).await
        }
        _ => Err("当前插件不支持此本机接口".into()),
    }
}
