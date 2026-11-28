use crate::{changed, models::*, AppContext};
use serde_json::Value;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_global_shortcut::GlobalShortcutExt;

pub fn settings_only(window: &WebviewWindow) -> AppResult<()> {
    if window.label() == "main" {
        Ok(())
    } else {
        Err("请通过应用主面板修改设置".into())
    }
}
pub(crate) fn plugin_access(window: &WebviewWindow, id: &str) -> AppResult<()> {
    if window
        .state::<crate::runtime::Runtimes>()
        .is_plugin(window.label(), id)
    {
        Ok(())
    } else {
        Err("不允许访问其他插件的数据".into())
    }
}
#[tauri::command]
pub async fn app_state(
    app: AppHandle,
    window: WebviewWindow,
    context: State<'_, AppContext>,
) -> AppResult<AppState> {
    settings_only(&window)?;
    let store = context.local.lock().await;
    Ok(AppState {
        version: app.package_info().version.to_string(),
        platform: if cfg!(target_os = "macos") {
            "darwin"
        } else if cfg!(windows) {
            "win32"
        } else {
            "linux"
        }
        .into(),
        preferences: store.preferences(),
        storage_directory: store.directory().to_string_lossy().into_owned(),
        legacy_database: store.has_legacy_database(),
    })
}
#[tauri::command]
pub async fn question_endpoint_settings(
    window: WebviewWindow,
    context: State<'_, AppContext>,
    environment: QueryEnvironment,
) -> AppResult<Value> {
    settings_only(&window)?;
    crate::question_host::endpoint_settings(&context, environment).await
}
#[tauri::command]
pub async fn save_question_endpoints(
    window: WebviewWindow,
    context: State<'_, AppContext>,
    environment: QueryEnvironment,
    input: crate::question_endpoints::QuestionEndpoints,
) -> AppResult<()> {
    settings_only(&window)?;
    crate::question_host::save_endpoints(&context, environment, input).await
}
#[tauri::command]
pub async fn choose_storage_directory(
    app: AppHandle,
    window: WebviewWindow,
    context: State<'_, AppContext>,
) -> AppResult<bool> {
    settings_only(&window)?;
    let current = context.local.lock().await.directory().to_owned();
    let Some(folder) = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .set_title("选择 WorkTool 存储目录")
        .set_directory(current)
        .pick_folder()
        .await
    else {
        return Ok(false);
    };
    let _guard = context.mutation.lock().await;
    context.local.lock().await.relocate(folder.path())?;
    changed(&app);
    Ok(true)
}
#[tauri::command]
pub async fn launcher_state(
    window: WebviewWindow,
    context: State<'_, AppContext>,
) -> AppResult<LauncherState> {
    if window.label() != "launcher" {
        return Err("不允许读取应用列表".into());
    }
    let shared = context.local.lock().await.shared();
    let mut recent = Vec::new();
    for item in shared.history {
        if !recent.contains(&item.plugin_id) {
            recent.push(item.plugin_id);
        }
    }
    Ok(LauncherState {
        connected: true,
        favorites: shared.favorites,
        recent,
    })
}
#[tauri::command]
pub async fn favorite(
    app: AppHandle,
    window: WebviewWindow,
    context: State<'_, AppContext>,
    id: String,
    value: bool,
) -> AppResult<()> {
    if window.label() != "launcher" {
        settings_only(&window)?;
    }
    let plugin_id = id.split('/').next().unwrap_or_default();
    let package = app
        .state::<crate::registry::Registry>()
        .installed(plugin_id)
        .ok_or("插件未启用")?;
    if id.split_once('/').is_some_and(|(_, feature)| {
        !package
            .manifest
            .features
            .iter()
            .any(|item| item.id == feature)
    }) {
        return Err("功能入口不存在".into());
    }
    context.local.lock().await.favorite(&id, value)?;
    changed(&app);
    Ok(())
}
pub async fn record(
    app: AppHandle,
    window: WebviewWindow,
    context: State<'_, AppContext>,
    id: String,
) -> AppResult<()> {
    plugin_access(&window, id.split('/').next().unwrap_or_default())?;
    context.local.lock().await.record(&id)?;
    changed(&app);
    Ok(())
}
pub async fn plugin_get(
    window: WebviewWindow,
    context: State<'_, AppContext>,
    id: String,
    key: String,
) -> AppResult<Value> {
    plugin_access(&window, &id)?;
    validate_storage_key(&key)?;
    Ok(context.local.lock().await.plugin_get(&id, &key))
}
pub async fn plugin_set(
    app: AppHandle,
    window: WebviewWindow,
    context: State<'_, AppContext>,
    id: String,
    key: String,
    value: Value,
) -> AppResult<()> {
    plugin_access(&window, &id)?;
    validate_storage_key(&key)?;
    if value.to_string().len() > 1024 * 1024 {
        return Err("单条插件数据不能超过 1 兆字节".into());
    }
    let _guard = context.mutation.lock().await;
    context.local.lock().await.plugin_set(&id, &key, value)?;
    changed(&app);
    Ok(())
}
#[tauri::command]
pub async fn read_clipboard(app: AppHandle, window: WebviewWindow) -> AppResult<String> {
    if window.label() != "launcher" {
        return Err("不允许读取剪贴板".into());
    }
    app.clipboard()
        .read_text()
        .map_err(|_| "无法读取剪贴板，请手动粘贴内容".into())
}
#[tauri::command]
pub async fn save_preferences(
    app: AppHandle,
    window: WebviewWindow,
    context: State<'_, AppContext>,
    mut value: LocalPreferences,
) -> AppResult<()> {
    settings_only(&window)?;
    if value.shortcut.is_empty() || value.shortcut.len() > 100 {
        return Err("快捷键格式不正确".into());
    }
    let _guard = context.mutation.lock().await;
    let mut local = context.local.lock().await;
    let old = local.preferences();
    let next_shortcut = crate::windows::parse_shortcut(&value.shortcut)?;
    if crate::clipboard::conflicts_with_launcher(&app, next_shortcut) {
        return Err("组合键与剪贴板快捷键冲突".into());
    }
    if crate::screenshot::conflicts(&app, next_shortcut) {
        return Err("组合键与截图快捷键冲突".into());
    }
    let old_shortcut = crate::windows::parse_shortcut(&old.shortcut).ok();
    // Compare parsed combinations, not aliases such as CommandOrControl and Control.
    // Retry registration when the saved shortcut failed to register at startup.
    let register_next = !app.global_shortcut().is_registered(next_shortcut);
    value.position = old.position.clone();
    let tap = app.state::<crate::shortcut_tap::ShortcutTap>();
    if crate::clipboard::conflicts_with_double_tap(&app, value.double_tap_key) {
        return Err("该双击按键已用于唤起剪贴板，请选择其他按键".into());
    }
    tap.prepare(&app, value.double_tap_key, true)?;
    if register_next {
        crate::windows::register_shortcut(&app, &value.shortcut)?;
    }
    if let Err(error) = local.set_preferences(value.clone()) {
        if register_next {
            let _ = app.global_shortcut().unregister(next_shortcut);
        }
        return Err(error);
    }
    if let Some(old_shortcut) = old_shortcut.filter(|old| *old != next_shortcut) {
        let _ = app.global_shortcut().unregister(old_shortcut);
    }
    tap.set_launcher(value.double_tap_key);
    crate::windows::set_floating(&app, &value).map_err(|_| "无法更新悬浮按钮")?;
    changed(&app);
    Ok(())
}
