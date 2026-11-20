use crate::{
    changed,
    database::{connect, migrate},
    models::*,
    AppContext,
};
use reqwest::Client;
use serde_json::Value;
use std::{collections::BTreeMap, time::Duration};
use tauri::{AppHandle, State, WebviewWindow};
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
    if window.label() == "main" || window.label() == format!("plugin-{id}")
        || (id == JSON_PLUGIN_ID && is_json_window(window.label())) {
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
    assert_plugin(&id)?;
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
    plugin_access(&window, &id)?;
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
pub async fn question_query(
    window: WebviewWindow,
    context: State<'_, AppContext>,
    question_id: String,
    scan_req_id: Option<String>,
    target: Option<String>,
    environment: Option<QueryEnvironment>,
    method: Option<String>,
) -> AppResult<QuestionLookup> {
    plugin_access(&window, QUESTION_PLUGIN_ID)?;
    if question_id.trim().is_empty() {
        return Err("请填写 question_id".into());
    }
    let environment = environment.unwrap_or_default();
    let target = target.as_deref().unwrap_or("both");
    let method = method.as_deref().unwrap_or("api");
    match method {
        "api" => {
            question_api_lookup(
                question_id.trim(),
                scan_req_id.as_deref(),
                target,
                environment,
            )
            .await
        }
        "database" => {
            context
                .databases
                .lock()
                .await
                .question_lookup(
                    question_id.trim(),
                    scan_req_id.as_deref(),
                    Some(target),
                    environment,
                )
                .await
        }
        _ => Err("查询方式不正确".into()),
    }
}

fn question_api_endpoint(environment: QueryEnvironment) -> &'static str {
    match environment {
        QueryEnvironment::Test => {
            "https://api.ebag-test.readboy.com/dream-qwen/v1/recognize/GetStudentSingleQuestionData"
        }
        QueryEnvironment::Production => {
            "https://api.ebag.readboy.com/dream-qwen/v1/recognize/GetStudentSingleQuestionData"
        }
    }
}

async fn question_api_lookup(
    question_id: &str,
    scan_req_id: Option<&str>,
    target: &str,
    environment: QueryEnvironment,
) -> AppResult<QuestionLookup> {
    if !matches!(target, "processed" | "judge" | "both") {
        return Err("查询类型不正确".into());
    }
    if question_id.is_empty() || !question_id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("question_id 必须是数字".into());
    }
    let question = question_id
        .parse::<u64>()
        .map_err(|_| "question_id 超出接口支持范围")?;
    if question == 0 {
        return Err("question_id 必须大于 0".into());
    }
    let scan = scan_req_id.filter(|value| !value.is_empty());
    let scan_number = match scan {
        Some(value) if !value.bytes().all(|byte| byte.is_ascii_digit()) => {
            return Err("scan_req_id 必须是数字".into());
        }
        Some(value) => {
            let number = value
                .parse::<u64>()
                .map_err(|_| "scan_req_id 超出接口支持范围")?;
            if number == 0 {
                return Err("scan_req_id 必须大于 0".into());
            }
            Some(number)
        }
        None => None,
    };
    if target == "judge" && scan_number.is_none() {
        return Err("查询判题结果前请填写 scan_req_id".into());
    }
    let body = match scan_number {
        Some(scan) if target != "processed" => {
            serde_json::json!({ "question_id": question, "scan_req_id": scan })
        }
        _ => serde_json::json!({ "question_id": question }),
    };
    let endpoint = question_api_endpoint(environment);
    let context = format!(
        "请求环境：{}\n请求地址：{}",
        environment_label(environment),
        endpoint
    );
    let response = Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(40))
        .build()
        .map_err(|error| format!("题目数据接口客户端初始化失败：{error}"))?
        .post(endpoint)
        .header("content-type", "application/json")
        .json(&body)
        .send()
        .await
        .map_err(|error| format!("{context}\n题目数据接口请求失败：{error}"))?;
    let status = response.status();
    let text = response.text().await.map_err(|error| {
        format!("{context}\n读取题目数据接口响应失败（HTTP {status}）：{error}")
    })?;
    if !status.is_success() {
        return Err(format!(
            "{context}\n题目数据接口返回 HTTP {status}\n响应内容：{}",
            excerpt(&text)
        ));
    }
    let payload: Value = serde_json::from_str(&text).map_err(|error| {
        format!(
            "{context}\n题目数据接口返回的不是有效 JSON（HTTP {status}）：{error}\n响应内容：{}",
            excerpt(&text)
        )
    })?;
    if payload
        .get("code")
        .and_then(Value::as_i64)
        .is_some_and(|code| code != 10000)
    {
        return Err(format!(
            "{context}\n题目数据接口返回业务错误\n响应内容：{}",
            excerpt(&text)
        ));
    }
    let data = payload
        .get("data")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            format!(
                "{context}\n题目数据接口响应缺少 data\n响应内容：{}",
                excerpt(&text)
            )
        })?;
    let rows = |key: &str| {
        data.get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let processed = if target == "judge" {
        Vec::new()
    } else {
        rows("processed_data")
            .into_iter()
            .map(normalize_question_row)
            .collect()
    };
    let judge = if target == "processed" {
        Vec::new()
    } else {
        rows("judge_req_resps")
            .into_iter()
            .map(normalize_question_row)
            .collect()
    };
    Ok(QuestionLookup {
        question_id: question_id.to_owned(),
        scan_req_id: scan.map(str::to_owned),
        processed,
        judge,
    })
}

fn environment_label(environment: QueryEnvironment) -> &'static str {
    match environment {
        QueryEnvironment::Test => "测试",
        QueryEnvironment::Production => "正式",
    }
}

fn excerpt(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= 8000 {
        text.to_owned()
    } else {
        format!(
            "{}\n…（响应内容过长，已截断）",
            text.chars().take(8000).collect::<String>()
        )
    }
}

fn wrapper_field<'a>(object: &'a serde_json::Map<String, Value>, name: &str) -> Option<&'a Value> {
    object
        .get(name)
        .or_else(|| object.get(&name.to_ascii_lowercase()))
}

fn unwrap_json_field(value: &Value) -> Value {
    let Some(object) = value.as_object() else {
        return value.clone();
    };
    if wrapper_field(object, "Valid").and_then(Value::as_bool) == Some(false) {
        return Value::Null;
    }
    let Some(text) = wrapper_field(object, "String").and_then(Value::as_str) else {
        return value.clone();
    };
    serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_owned()))
}

fn unwrap_time_field(value: &Value) -> Value {
    let Some(object) = value.as_object() else {
        return value.clone();
    };
    if wrapper_field(object, "Valid").and_then(Value::as_bool) == Some(false) {
        return Value::Null;
    }
    wrapper_field(object, "Time")
        .cloned()
        .unwrap_or(Value::Null)
}

fn normalize_question_row(value: Value) -> Value {
    let Value::Object(mut object) = value else {
        return value;
    };
    for key in ["RequestJson", "ResponseJson"] {
        if let Some(value) = object.get_mut(key) {
            *value = unwrap_json_field(value);
        }
    }
    for key in ["CreateTime", "UpdateTime"] {
        if let Some(value) = object.get_mut(key) {
            *value = unwrap_time_field(value);
        }
    }
    Value::Object(object)
}

#[tauri::command]
pub async fn read_clipboard(app: AppHandle, window: WebviewWindow) -> AppResult<String> {
    if !matches!(window.label(), "main" | "launcher" | "plugin-question-lookup")
        && !is_json_window(window.label()) {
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

#[cfg(test)]
mod tests {
    use super::normalize_question_row;
    use serde_json::json;

    #[test]
    fn unwraps_json_and_time_wrappers_from_question_api_rows() {
        let normalized = normalize_question_row(json!({
            "RequestJson": { "String": "{\"question\": 1}", "Valid": true },
            "ResponseJson": { "String": "{\"judge\": true}", "Valid": true },
            "CreateTime": { "Time": "2026-10-15T14:13:09+08:00", "Valid": true },
            "UpdateTime": { "Time": "2026-10-15T16:59:20+08:00", "Valid": true },
        }));
        assert_eq!(normalized["RequestJson"]["question"], 1);
        assert_eq!(normalized["ResponseJson"]["judge"], true);
        assert_eq!(normalized["CreateTime"], "2026-10-15T14:13:09+08:00");
        assert_eq!(normalized["UpdateTime"], "2026-10-15T16:59:20+08:00");
    }

    #[test]
    fn invalid_wrappers_become_null_and_malformed_json_stays_visible() {
        let normalized = normalize_question_row(json!({
            "RequestJson": { "String": "", "Valid": false },
            "ResponseJson": { "String": "not-json", "Valid": true },
            "CreateTime": { "Time": "", "Valid": false },
            "UpdateTime": { "Time": "2026-10-15T16:59:20+08:00", "Valid": false },
        }));
        assert!(normalized["RequestJson"].is_null());
        assert_eq!(normalized["ResponseJson"], "not-json");
        assert!(normalized["CreateTime"].is_null());
        assert!(normalized["UpdateTime"].is_null());
    }
}
