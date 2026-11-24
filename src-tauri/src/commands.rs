use crate::{
    changed,
    database::{connect, migrate},
    models::*,
    AppContext,
};
use serde_json::Value;
use std::collections::BTreeMap;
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
async fn app_uses_database(context: &AppContext) -> bool {
    context.local.lock().await.has_connection("app")
}
fn connection_access(window: &WebviewWindow, scope: &str) -> AppResult<()> {
    assert_scope(scope)?;
    if window.label() == "main" {
        return Ok(());
    }
    let id = scope
        .strip_prefix("plugin:")
        .ok_or("请通过管理中心配置默认数据库")?;
    plugin_access(
        window,
        if scope == QueryEnvironment::Production.database_scope() {
            QUESTION_PLUGIN_ID
        } else {
            id
        },
    )
}
#[tauri::command]
pub async fn plugin_connection(
    window: WebviewWindow,
    context: State<'_, AppContext>,
    id: String,
    environment: Option<QueryEnvironment>,
) -> AppResult<Value> {
    plugin_access(&window, &id)?;
    let scope = if id == QUESTION_PLUGIN_ID {
        environment.unwrap_or_default().database_scope().to_owned()
    } else {
        format!("plugin:{id}")
    };
    let store = context.local.lock().await;
    let profile = store.connection(&scope).ok().flatten().map(|c| c.profile());
    let configured = store.has_connection(&scope);
    drop(store);
    let connected = context.databases.lock().await.pools.contains_key(&scope);
    Ok(serde_json::json!({ "profile": profile, "configured": configured, "connected": connected }))
}
async fn resolved(
    context: &AppContext,
    scope: &str,
    mut input: DatabaseInput,
) -> AppResult<DatabaseInput> {
    assert_scope(scope)?;
    input.validate()?;
    if input.password.is_none() {
        input.password = context
            .local
            .lock()
            .await
            .connection(scope)?
            .and_then(|old| old.password);
    }
    input.host = input.host.trim().into();
    input.user = input.user.trim().into();
    input.database = input.database.trim().into();
    Ok(input)
}
pub async fn connect_saved(context: &AppContext, scope: &str) -> AppResult<()> {
    let config = context.local.lock().await.connection(scope)?;
    if let Some(config) = config {
        let pool = connect(&config).await?;
        if scope == "app" {
            if let Err(error) = migrate(&pool, &config.database).await {
                pool.close().await;
                return Err(error);
            }
        }
        context
            .databases
            .lock()
            .await
            .replace(scope.into(), pool)
            .await;
    }
    Ok(())
}
#[tauri::command]
pub async fn app_state(
    app: AppHandle,
    window: WebviewWindow,
    context: State<'_, AppContext>,
) -> AppResult<AppState> {
    settings_only(&window)?;
    let store = context.local.lock().await;
    let mut plugin_databases = BTreeMap::new();
    // 损坏或不可解密的凭据不阻止设置页打开，仍可移除或重新输入。
    for scope in store.stored_connections() {
        if let (Some(id), Ok(Some(config))) =
            (scope.strip_prefix("plugin:"), store.connection(&scope))
        {
            plugin_databases.insert(id.into(), config.profile());
        }
    }
    let database = store
        .connection("app")
        .ok()
        .flatten()
        .map(|config| config.profile());
    let preferences = store.preferences();
    let has_connection = store.has_connection("app");
    let stored_connections = store.stored_connections();
    drop(store);
    let mut status = context.databases.lock().await.status.clone();
    if has_connection && database.is_none() {
        status.message = "本机凭据无法解密，请移除旧配置后重新填写".into();
        status.connected = false;
    }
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
        preferences,
        database,
        plugin_databases,
        stored_connections,
        status,
    })
}
#[tauri::command]
pub async fn test_database(
    window: WebviewWindow,
    context: State<'_, AppContext>,
    scope: String,
    input: DatabaseInput,
) -> AppResult<String> {
    connection_access(&window, &scope)?;
    let config = resolved(&context, &scope, input).await?;
    let pool = connect(&config).await?;
    pool.close().await;
    Ok("连接成功".into())
}
#[tauri::command]
pub async fn save_database(
    app: AppHandle,
    window: WebviewWindow,
    context: State<'_, AppContext>,
    scope: String,
    input: DatabaseInput,
) -> AppResult<String> {
    connection_access(&window, &scope)?;
    let _guard = context.mutation.lock().await;
    let config = resolved(&context, &scope, input).await?;
    let pool = connect(&config).await?;
    if scope == "app" {
        if let Err(error) = migrate(&pool, &config.database).await {
            pool.close().await;
            return Err(error);
        }
    }
    if let Err(error) = context.local.lock().await.save_connection(&scope, &config) {
        pool.close().await;
        return Err(error);
    }
    context
        .databases
        .lock()
        .await
        .replace(scope.clone(), pool)
        .await;
    changed(&app);
    Ok(if scope == "app" {
        "连接已启用，应用表结构已就绪"
    } else {
        "外部数据源已保存"
    }
    .into())
}
#[tauri::command]
pub async fn remove_database(
    app: AppHandle,
    window: WebviewWindow,
    context: State<'_, AppContext>,
    scope: String,
) -> AppResult<()> {
    connection_access(&window, &scope)?;
    assert_scope(&scope)?;
    let _guard = context.mutation.lock().await;
    context.local.lock().await.remove_connection(&scope)?;
    context.databases.lock().await.remove(&scope).await;
    changed(&app);
    Ok(())
}
#[tauri::command]
pub async fn reconnect(
    app: AppHandle,
    window: WebviewWindow,
    context: State<'_, AppContext>,
) -> AppResult<String> {
    settings_only(&window)?;
    let _guard = context.mutation.lock().await;
    connect_saved(&context, "app").await?;
    context.databases.lock().await.check().await?;
    changed(&app);
    Ok("应用数据库已连接".into())
}
#[tauri::command]
pub async fn shared_state(
    window: WebviewWindow,
    context: State<'_, AppContext>,
) -> AppResult<SharedState> {
    settings_only(&window)?;
    if app_uses_database(&context).await {
        context.databases.lock().await.shared().await
    } else {
        Ok(context.local.lock().await.shared())
    }
}
#[tauri::command]
pub async fn launcher_state(
    window: WebviewWindow,
    context: State<'_, AppContext>,
) -> AppResult<LauncherState> {
    if window.label() != "launcher" {
        return Err("不允许读取应用列表".into());
    }
    let shared = if app_uses_database(&context).await {
        context.databases.lock().await.shared().await?
    } else {
        context.local.lock().await.shared()
    };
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
    if app_uses_database(&context).await {
        context.databases.lock().await.favorite(&id, value).await?;
    } else {
        context.local.lock().await.favorite(&id, value)?;
    }
    changed(&app);
    Ok(())
}
#[tauri::command]
pub async fn record(
    app: AppHandle,
    window: WebviewWindow,
    context: State<'_, AppContext>,
    id: String,
) -> AppResult<()> {
    plugin_access(&window, id.split('/').next().unwrap_or_default())?;
    if app_uses_database(&context).await {
        context.databases.lock().await.record(&id).await?;
    } else {
        context.local.lock().await.record(&id)?;
    }
    changed(&app);
    Ok(())
}
#[tauri::command]
pub async fn plugin_get(
    window: WebviewWindow,
    context: State<'_, AppContext>,
    id: String,
    key: String,
) -> AppResult<Value> {
    plugin_access(&window, &id)?;
    validate_storage_key(&key)?;
    if app_uses_database(&context).await {
        context.databases.lock().await.get(&id, &key).await
    } else {
        Ok(context.local.lock().await.plugin_get(&id, &key))
    }
}
#[tauri::command]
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
    if app_uses_database(&context).await {
        context.databases.lock().await.set(&id, &key, value).await?;
    } else {
        context.local.lock().await.plugin_set(&id, &key, value)?;
    }
    changed(&app);
    Ok(())
}
#[tauri::command]
pub async fn plugin_query(
    window: WebviewWindow,
    context: State<'_, AppContext>,
    id: String,
    sql: String,
) -> AppResult<Vec<Value>> {
    plugin_access(&window, &id)?;
    context
        .databases
        .lock()
        .await
        .external_query(&id, &sql)
        .await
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
    let old_shortcut = crate::windows::parse_shortcut(&old.shortcut).ok();
    // Compare parsed combinations, not aliases such as CommandOrControl and Control.
    // Retry registration when the saved shortcut failed to register at startup.
    let register_next = !app.global_shortcut().is_registered(next_shortcut);
    value.position = old.position.clone();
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
    crate::windows::set_floating(&app, &value).map_err(|_| "无法更新悬浮按钮")?;
    changed(&app);
    Ok(())
}
