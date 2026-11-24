use crate::{commands::plugin_access, models::*, registry::Package, worker::Workers, AppContext};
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
        "question_query" => {
            let method = args.get("method").and_then(Value::as_str).unwrap_or("api");
            if !matches!(method, "api" | "database") {
                return Err("查询方式不正确".into());
            }
            let config = if method == "database" {
                Some(
                    context
                        .local
                        .lock()
                        .await
                        .connection(environment.database_scope())?
                        .ok_or(match environment {
                            QueryEnvironment::Test => "请先在连接设置中配置测试环境数据库",
                            QueryEnvironment::Production => "请先在连接设置中配置正式环境数据库",
                        })?,
                )
            } else {
                None
            };
            args["database"] = json!(config);
        }
        "student_image_query"
        | "task_base_info"
        | "task_grade_detail"
        | "task_resources"
        | "task_study_report" => {
            let credentials = context
                .local
                .lock()
                .await
                .student_api(environment)?
                .ok_or("请先配置当前环境的接口认证信息")?;
            args["credentials"] = json!(credentials);
        }
        "machine_judge" => {}
        _ => return Err("未知的题目查询操作".into()),
    }
    app.state::<Workers>()
        .execute(package, operation, args)
        .await
}
