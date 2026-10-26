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
    assert_plugin(id)?;
    if window.label() == "main" || window.label() == format!("plugin-{id}") {
        Ok(())
    } else {
        Err("不允许访问其他插件的数据".into())
    }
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
    for id in PLUGIN_IDS {
        if let Ok(Some(config)) = store.connection(&format!("plugin:{id}")) {
            plugin_databases.insert((*id).into(), config.profile());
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
    context.databases.lock().await.shared().await
}
#[tauri::command]
pub async fn launcher_state(
    window: WebviewWindow,
    context: State<'_, AppContext>,
) -> AppResult<LauncherState> {
    if window.label() != "launcher" {
        return Err("不允许读取应用列表".into());
    }
    let mut databases = context.databases.lock().await;
    if !databases.status.connected {
        return Ok(LauncherState {
            connected: false,
            favorites: vec![],
            recent: vec![],
        });
    }
    let shared = databases.shared().await?;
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
    assert_plugin(&id)?;
    context.databases.lock().await.favorite(&id, value).await?;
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
    plugin_access(&window, &id)?;
    context.databases.lock().await.record(&id).await?;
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
    context.databases.lock().await.get(&id, &key).await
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
    context.databases.lock().await.set(&id, &key, value).await?;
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
pub async fn question_query(
    window: WebviewWindow,
    context: State<'_, AppContext>,
    question_id: String,
    scan_req_id: Option<String>,
    target: Option<String>,
    environment: Option<QueryEnvironment>,
) -> AppResult<QuestionLookup> {
    plugin_access(&window, QUESTION_PLUGIN_ID)?;
    if question_id.trim().is_empty() {
        return Err("请填写 question_id".into());
    }
    context
        .databases
        .lock()
        .await
        .question_lookup(
            question_id.trim(),
            scan_req_id.as_deref(),
            target.as_deref(),
            environment.unwrap_or_default(),
        )
        .await
}
#[tauri::command]
pub async fn read_clipboard(app: AppHandle, window: WebviewWindow) -> AppResult<String> {
    if !matches!(window.label(), "main" | "plugin-question-lookup") {
        return Err("不允许读取剪贴板".into());
    }
    app.clipboard()
        .read_text()
        .map_err(|_| "无法读取剪贴板，请手动填写编号".into())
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
    value.position = old.position.clone();
    if value.shortcut != old.shortcut {
        crate::windows::register_shortcut(&app, &value.shortcut)?;
    }
    if let Err(error) = local.set_preferences(value.clone()) {
        if value.shortcut != old.shortcut {
            let _ = app.global_shortcut().unregister(value.shortcut.as_str());
        }
        return Err(error);
    }
    if value.shortcut != old.shortcut {
        let _ = app.global_shortcut().unregister(old.shortcut.as_str());
    }
    if let Some(floating) = app.get_webview_window("floating") {
        if value.floating {
            floating.show().map_err(|_| "无法显示悬浮按钮")?;
        } else {
            floating.hide().map_err(|_| "无法隐藏悬浮按钮")?;
        }
    }
    changed(&app);
    Ok(())
}
