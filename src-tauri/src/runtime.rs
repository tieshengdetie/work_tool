use crate::{
    changed, commands,
    models::AppResult,
    registry::{Package, Registry},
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
    AppHandle, Manager, State, UriSchemeContext, WebviewWindow,
};
use tauri_plugin_clipboard_manager::ClipboardExt;

struct Instance {
    package: Arc<Package>,
    feature: String,
    input: Option<String>,
    token: String,
    detached: bool,
    pinned: bool,
    dirty: bool,
    from_input: bool,
}
#[derive(Default)]
pub struct Runtimes {
    instances: Mutex<BTreeMap<String, Instance>>,
    lifecycle: tokio::sync::Mutex<()>,
}
impl Runtimes {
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
) -> AppResult<()> {
    let runtimes = app.state::<Runtimes>();
    let _lifecycle = runtimes.lifecycle.lock().await;
    let package = app
        .state::<Registry>()
        .installed(&id)
        .ok_or("请先安装并启用插件")?;
    let feature = match feature {
        Some(id) => package
            .manifest
            .features
            .iter()
            .find(|f| f.id == id)
            .ok_or("功能入口不存在")?,
        None => &package.manifest.features[0],
    };
    if let Some(text) = &input {
        if !feature
            .input
            .as_ref()
            .is_some_and(|rule| rule.matches(text))
        {
            return Err("输入内容或大小不符合此功能的匹配规则".into());
        }
    }
    let key = format!("{id}/{}", feature.id);
    let previous = if input.is_none() {
        runtimes
            .instances
            .lock()
            .unwrap()
            .iter()
            .find(|(_, instance)| {
                Arc::ptr_eq(&instance.package, &package)
                    && instance.feature == feature.id
                    && !instance.from_input
            })
            .map(|(label, _)| label.clone())
    } else {
        None
    };
    if let Some(window) = previous.and_then(|label| app.get_webview_window(&label)) {
        if detached {
            configure_detach(&window, &runtimes)?;
        }
        let _ = window.unminimize();
        window
            .show()
            .and_then(|_| window.set_focus())
            .map_err(|e| e.to_string())?;
        let _ = commands::record(app.clone(), window, app.state(), key).await;
        return Ok(());
    }
    let token: String = rand::thread_rng()
        .sample_iter(Alphanumeric)
        .take(40)
        .map(char::from)
        .collect();
    let label = format!("plugin-{token}");
    let title = format!("{} · WorkTool", package.manifest.name);
    runtimes.instances.lock().unwrap().insert(
        label.clone(),
        Instance {
            feature: feature.id.clone(),
            package,
            from_input: input.is_some(),
            input,
            token,
            detached,
            pinned: false,
            dirty: false,
        },
    );
    let result = (|| {
        let window =
            windows::build(app, &label, "view=plugin", false).map_err(|e| e.to_string())?;
        #[cfg(windows)]
        if let Err(error) = restrict_frames(&window, &label) {
            let _ = window.destroy();
            return Err(error);
        }
        let setup = window
            .set_title(&title)
            .and_then(|_| window.set_decorations(detached))
            .and_then(|_| window.set_skip_taskbar(!detached))
            .and_then(|_| window.center())
            .and_then(|_| window.show())
            .and_then(|_| window.set_focus());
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
    if commands::record(app.clone(), window, app.state(), key)
        .await
        .is_err()
    {
        changed(app);
    }
    Ok(())
}

#[cfg(windows)]
fn restrict_frames(window: &WebviewWindow, label: &str) -> AppResult<()> {
    use webview2_com::{take_pwstr, NavigationStartingEventHandler};
    let token = label.strip_prefix("plugin-").ok_or("工作区标识无效")?;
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

pub fn forget_window(app: &AppHandle, label: &str) {
    let instance = app
        .state::<Runtimes>()
        .instances
        .lock()
        .unwrap()
        .remove(label);
    if let Some(instance) = instance {
        changed(app);
        if instance.package.worker.is_some() {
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
        "back" if !detached => {
            window.hide().map_err(|e| e.to_string())?;
            windows::show_launcher(&app);
            Ok(())
        }
        "close" => window.close().map_err(|e| e.to_string()),
        "destroy-confirmed" => window.destroy().map_err(|e| e.to_string()),
        "destroy-clean" if !dirty => window.destroy().map_err(|e| e.to_string()),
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
            // Avoid loading script or style subresources from an opaque iframe origin.
            let script = std::str::from_utf8(&package.script)
                .unwrap()
                .replace("\r\n", "\n")
                .replace('\r', "\n");
            let script = escape_html_end(&script, "script");
            let style = escape_html_end(std::str::from_utf8(&package.style).unwrap(), "style");
            let hash = STANDARD.encode(Sha256::digest(script.as_bytes()));
            let images = if package.manifest.permissions.contains("images.remote") {
                " https: http:"
            } else {
                ""
            };
            return response.header("Content-Type", "text/html; charset=utf-8")
                .header("Content-Security-Policy", format!("default-src 'none'; script-src 'sha256-{hash}'; style-src 'unsafe-inline'; img-src data: blob:{images}; connect-src 'none'; object-src 'none'; child-src 'none'; base-uri 'none'; form-action 'none'"))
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
            let success = if local.has_connection("app") {
                drop(local);
                context
                    .databases
                    .lock()
                    .await
                    .compare_and_set(&id, &key, expected, value)
                    .await?
            } else if local.plugin_get(&id, &key) == expected {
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
        "database.query" => {
            require(&package, "database.read")?;
            encode(commands::plugin_query(window, context, id, arg(&args, "sql")?).await)
        }
        "database.connection" | "database.test" | "database.save" | "database.remove" => {
            if !package.manifest.external_database {
                return Err("插件未获授权：数据库配置".into());
            }
            if operation == "database.connection" {
                return commands::plugin_connection(
                    window,
                    context,
                    id,
                    arg(&args, "environment")?,
                )
                .await;
            }
            let scope: String = arg(&args, "scope")?;
            if scope != format!("plugin:{id}")
                && !(package.manifest.permissions.contains("native.question")
                    && scope == crate::models::QueryEnvironment::Production.database_scope())
            {
                return Err("插件只能配置自己的数据源".into());
            }
            match operation.as_str() {
                "database.test" => encode(
                    commands::test_database(window, context, scope, arg(&args, "input")?).await,
                ),
                "database.save" => encode(
                    commands::save_database(
                        app.clone(),
                        window,
                        context,
                        scope,
                        arg(&args, "input")?,
                    )
                    .await,
                ),
                _ => encode(commands::remove_database(app.clone(), window, context, scope).await),
            }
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
