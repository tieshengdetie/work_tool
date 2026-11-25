use crate::{
    commands::plugin_access,
    local::LocalStore,
    models::*,
    question_endpoints::{parse_address, QuestionEndpoints, JUDGE_PATH},
    registry::Package,
    worker::Workers,
    AppContext,
};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager, WebviewWindow};

pub async fn student_api_profile(
    window: &WebviewWindow,
    context: &AppContext,
    environment: Option<QueryEnvironment>,
) -> AppResult<Value> {
    plugin_access(window, QUESTION_PLUGIN_ID)?;
    let config = context
        .local
        .lock()
        .await
        .student_api(environment.unwrap_or_default())?;
    Ok(match config {
        Some(c) => {
            json!({ "configured": true, "userId": c.user_id, "userType": c.user_type, "platform": c.platform })
        }
        None => json!({ "configured": false, "userId": "", "userType": "100", "platform": "4" }),
    })
}

pub async fn save_student_api(
    window: &WebviewWindow,
    context: &AppContext,
    mut input: StudentApiCredentials,
    environment: Option<QueryEnvironment>,
) -> AppResult<()> {
    plugin_access(window, QUESTION_PLUGIN_ID)?;
    input.token = input.token.trim().into();
    input.user_id = input.user_id.trim().into();
    input.user_type = input.user_type.trim().into();
    input.platform = input.platform.trim().into();
    let mut store = context.local.lock().await;
    let environment = environment.unwrap_or_default();
    if input.token.is_empty() {
        input.token = store
            .student_api(environment)?
            .ok_or("当前环境首次配置请填写接口令牌")?
            .token;
    }
    store.save_student_api(&input, environment)
}

fn settings_key(environment: QueryEnvironment) -> String {
    format!("api-endpoints.{}", environment.as_str())
}

fn legacy_judge_address(value: &str) -> AppResult<String> {
    let mut url = parse_address(value.trim())?;
    let prefix = url.path().trim_end_matches('/');
    let path = if prefix.ends_with(JUDGE_PATH) {
        prefix.to_owned()
    } else {
        format!("{prefix}{JUDGE_PATH}")
    };
    url.set_path(&path);
    Ok(url.to_string())
}

fn saved_addresses(
    store: &LocalStore,
    environment: QueryEnvironment,
    defaults: &QuestionEndpoints,
) -> AppResult<QuestionEndpoints> {
    let saved = store.plugin_get(QUESTION_PLUGIN_ID, &settings_key(environment));
    let input = if saved.is_null() {
        let legacy = store.plugin_get(
            QUESTION_PLUGIN_ID,
            &format!("machine-judge-host.{}", environment.as_str()),
        );
        QuestionEndpoints {
            machine_judge: legacy
                .as_str()
                .and_then(|host| legacy_judge_address(host).ok())
                .unwrap_or_default(),
            ..QuestionEndpoints::default()
        }
    } else {
        serde_json::from_value(saved).map_err(|_| "已保存的接口地址格式无效")?
    };
    input.validated(defaults)
}

pub async fn endpoint_settings(
    context: &AppContext,
    environment: QueryEnvironment,
) -> AppResult<Value> {
    let defaults = QuestionEndpoints::defaults(environment);
    let store = context.local.lock().await;
    let current = saved_addresses(&store, environment, &defaults)?;
    Ok(json!({ "current": current, "defaults": defaults }))
}

pub async fn save_endpoints(
    context: &AppContext,
    environment: QueryEnvironment,
    input: QuestionEndpoints,
) -> AppResult<()> {
    let mut store = context.local.lock().await;
    persist_addresses(&mut store, environment, input)
}

fn persist_addresses(
    store: &mut LocalStore,
    environment: QueryEnvironment,
    input: QuestionEndpoints,
) -> AppResult<()> {
    let defaults = QuestionEndpoints::defaults(environment);
    let addresses = input.validated(&defaults)?;
    let defaults = json!(defaults);
    let mut overrides = json!(addresses);
    if let Some(fields) = overrides.as_object_mut() {
        fields.retain(|key, value| value != &defaults[key]);
    }
    store.plugin_set(QUESTION_PLUGIN_ID, &settings_key(environment), overrides)
}

pub async fn request(
    package: &Package,
    app: &AppHandle,
    window: &WebviewWindow,
    operation: &str,
    mut args: Value,
) -> AppResult<Value> {
    plugin_access(window, QUESTION_PLUGIN_ID)?;
    let context = app.state::<AppContext>();
    let environment: QueryEnvironment = serde_json::from_value::<Option<QueryEnvironment>>(
        args.get("environment").cloned().unwrap_or(Value::Null),
    )
    .map_err(|_| "查询环境无效")?
    .unwrap_or_default();
    match operation {
        "student_api_profile" => {
            return student_api_profile(window, &context, Some(environment)).await
        }
        "save_student_api" => {
            let input = serde_json::from_value(args.get("input").cloned().unwrap_or(Value::Null))
                .map_err(|_| "接口认证配置格式无效")?;
            save_student_api(window, &context, input, Some(environment)).await?;
            return Ok(Value::Null);
        }
        "question_endpoint_settings" => return endpoint_settings(&context, environment).await,
        "save_question_endpoints" => {
            let input = serde_json::from_value(args.get("input").cloned().unwrap_or(Value::Null))
                .map_err(|_| "接口地址配置格式无效")?;
            save_endpoints(&context, environment, input).await?;
            return Ok(Value::Null);
        }
        "question_query"
        | "machine_judge"
        | "student_image_query"
        | "task_base_info"
        | "task_grade_detail"
        | "task_resources"
        | "task_study_report" => {}
        _ => return Err("未知的题目查询操作".into()),
    }
    {
        let store = context.local.lock().await;
        let addresses = saved_addresses(
            &store,
            environment,
            &QuestionEndpoints::defaults(environment),
        )?;
        args["endpoints"] = json!(addresses);
        if !matches!(operation, "question_query" | "machine_judge") {
            let credentials = store
                .student_api(environment)?
                .ok_or("请先配置当前环境的接口认证信息")?;
            args["credentials"] = json!(credentials);
        }
    }
    app.state::<Workers>()
        .execute(package, operation, args)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overrides_persist_per_environment_and_reset_supersedes_legacy_host() {
        let dir = tempfile::tempdir().unwrap();
        let test = QueryEnvironment::Test;
        let production = QueryEnvironment::Production;
        let test_defaults = QuestionEndpoints::defaults(test);
        let production_defaults = QuestionEndpoints::defaults(production);
        let mut store = LocalStore::open(dir.path().into()).unwrap();
        store
            .plugin_set(
                QUESTION_PLUGIN_ID,
                "machine-judge-host.test",
                json!("https://judge.example.test/proxy/"),
            )
            .unwrap();
        let test_addresses = saved_addresses(&store, test, &test_defaults).unwrap();
        assert_eq!(
            test_addresses.machine_judge,
            format!("https://judge.example.test/proxy{JUDGE_PATH}")
        );

        persist_addresses(
            &mut store,
            production,
            QuestionEndpoints {
                task_base_info: "https://production.example.test/tasks".into(),
                ..QuestionEndpoints::default()
            },
        )
        .unwrap();
        persist_addresses(&mut store, test, test_defaults.clone()).unwrap();
        drop(store);

        let store = LocalStore::open(dir.path().into()).unwrap();
        let test_addresses = saved_addresses(&store, test, &test_defaults).unwrap();
        assert_eq!(test_addresses.machine_judge, test_defaults.machine_judge);
        assert_eq!(test_addresses.task_base_info, test_defaults.task_base_info);
        let production_addresses =
            saved_addresses(&store, production, &production_defaults).unwrap();
        assert_eq!(
            production_addresses.task_base_info,
            "https://production.example.test/tasks"
        );
        assert_eq!(production_addresses.question, production_defaults.question);
        assert_eq!(
            store.plugin_get(QUESTION_PLUGIN_ID, &settings_key(production)),
            json!({ "taskBaseInfo": "https://production.example.test/tasks" })
        );
    }
}
