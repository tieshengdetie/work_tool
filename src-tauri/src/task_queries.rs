use crate::{
    commands::plugin_access,
    models::*,
    student_images::{error_details, response_excerpt},
    AppContext,
};
use reqwest::{header::HeaderValue, redirect::Policy, Client, StatusCode};
use serde_json::Value;
use std::time::Duration;
use tauri::{State, WebviewWindow};

#[derive(Clone, Copy)]
enum TaskEndpoint {
    BaseInfo,
    GradeDetail,
    Resources,
    StudyReport,
}

fn endpoint(environment: QueryEnvironment, method: TaskEndpoint) -> String {
    let host = match environment {
        QueryEnvironment::Test => "https://api.ebag-test.readboy.com",
        QueryEnvironment::Production => "https://api.ebag.readboy.com",
    };
    let method = match method {
        TaskEndpoint::BaseInfo => "getTaskBaseInfo",
        TaskEndpoint::GradeDetail => "gradeOfDetail",
        TaskEndpoint::Resources => "getResourceByTaskId",
        TaskEndpoint::StudyReport => "taskStudyReport",
    };
    format!("{host}/ai-learning/api/v2/taskCenterNew/{method}")
}

fn validate_id(value: &str, name: &str) -> AppResult<()> {
    if value.is_empty() || value.len() > 20 || !value.bytes().all(|c| c.is_ascii_digit()) {
        return Err(format!("{name} 必须是 1～20 位数字"));
    }
    Ok(())
}

fn stringify_ids(value: &mut Value) {
    match value {
        Value::Object(object) => {
            for (key, child) in object {
                if (key == "id" || key.ends_with("_id")) && child.is_number() {
                    *child = Value::String(child.to_string());
                } else {
                    stringify_ids(child);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(stringify_ids),
        _ => {}
    }
}

fn read_response(status: StatusCode, body: &str, token: &str) -> AppResult<Value> {
    let failure =
        |message: String| format!("{message}\n响应内容：\n{}", response_excerpt(body, token));
    if !status.is_success() {
        return Err(failure(format!(
            "任务查询接口返回 HTTP {status}{}",
            if matches!(status.as_u16(), 401 | 403) {
                "，请检查当前环境的接口认证信息和权限"
            } else {
                ""
            }
        )));
    }
    let mut payload: Value = serde_json::from_str(body)
        .map_err(|error| failure(format!("接口响应不是有效 JSON（HTTP {status}）：{error}")))?;
    // ai-learning 的成功业务码为 1，与学生作答图接口的 10000 不同。
    if payload.get("code").and_then(Value::as_i64) != Some(1) {
        let code = payload
            .get("code")
            .map(Value::to_string)
            .unwrap_or_else(|| "未知".into());
        return Err(failure(format!(
            "任务查询失败（HTTP {status}，业务码 {code}），请查看下方 msg 和追踪信息"
        )));
    }
    if !payload.get("data").is_some_and(Value::is_object) {
        return Err(failure("接口响应缺少 data 数据对象".into()));
    }
    stringify_ids(&mut payload);
    Ok(payload)
}

async fn request(
    context: &AppContext,
    environment: QueryEnvironment,
    method: TaskEndpoint,
    params: Vec<(&str, String)>,
) -> AppResult<Value> {
    let endpoint = endpoint(environment, method);
    let credentials = context
        .local
        .lock()
        .await
        .student_api(environment)?
        .ok_or("请先配置当前环境的接口认证信息（与学生作答图查询共用）")?;
    credentials.validate()?;
    let origin = match environment {
        QueryEnvironment::Test => "https://ebag-test.readboy.com",
        QueryEnvironment::Production => "https://ebag.readboy.com",
    };
    let detailed_error = |message: String| {
        format!(
            "请求环境：{}\n请求地址：{endpoint}\n查询参数：{}\n请求平台：{}\n{message}",
            match environment {
                QueryEnvironment::Test => "测试环境",
                QueryEnvironment::Production => "正式环境",
            },
            params
                .iter()
                .map(|(key, value)| format!("{key}={value}"))
                .collect::<Vec<_>>()
                .join("，"),
            credentials.platform,
        )
    };
    let mut token = HeaderValue::from_str(&credentials.token).map_err(|_| "接口令牌格式不正确")?;
    token.set_sensitive(true);
    let client = Client::builder()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(40))
        .build()
        .map_err(|error| detailed_error(error_details(&error, &credentials.token)))?;
    let response = client
        .get(&endpoint)
        .query(&params)
        .header("accept", "application/json")
        .header("origin", origin)
        .header("referer", format!("{origin}/"))
        .header("token", token)
        .header("user_id", &credentials.user_id)
        .header("user_type", &credentials.user_type)
        .header("platform", &credentials.platform)
        .send()
        .await
        .map_err(|error| {
            detailed_error(format!(
                "{}：\n{}",
                if error.is_timeout() {
                    "接口请求超时"
                } else {
                    "任务接口请求失败"
                },
                error_details(&error, &credentials.token)
            ))
        })?;
    let status = response.status();
    let body = response.text().await.map_err(|error| {
        detailed_error(format!(
            "读取接口响应失败（HTTP {status}）：\n{}",
            error_details(&error, &credentials.token)
        ))
    })?;
    read_response(status, &body, &credentials.token).map_err(detailed_error)
}

#[tauri::command]
pub async fn task_base_info(
    window: WebviewWindow,
    context: State<'_, AppContext>,
    task_id: String,
    environment: Option<QueryEnvironment>,
) -> AppResult<Value> {
    plugin_access(&window, QUESTION_PLUGIN_ID)?;
    validate_id(&task_id, "task_id")?;
    request(
        &context,
        environment.unwrap_or_default(),
        TaskEndpoint::BaseInfo,
        vec![("task_id", task_id)],
    )
    .await
}

#[tauri::command]
pub async fn task_grade_detail(
    window: WebviewWindow,
    context: State<'_, AppContext>,
    task_id: String,
    class_id: String,
    class_type: u32,
    student_name: String,
    environment: Option<QueryEnvironment>,
) -> AppResult<Value> {
    plugin_access(&window, QUESTION_PLUGIN_ID)?;
    validate_id(&task_id, "task_id")?;
    validate_id(&class_id, "class_id")?;
    if student_name.chars().count() > 100 {
        return Err("学生姓名筛选最多 100 个字符".into());
    }
    request(
        &context,
        environment.unwrap_or_default(),
        TaskEndpoint::GradeDetail,
        vec![
            ("task_id", task_id),
            ("class_id", class_id),
            ("class_type", class_type.to_string()),
            ("student_name", student_name.trim().to_owned()),
            ("low_rate", "0".into()),
            ("high_rate", "100".into()),
            ("question_type", "0".into()),
        ],
    )
    .await
}

#[tauri::command]
pub async fn task_resources(
    window: WebviewWindow,
    context: State<'_, AppContext>,
    task_id: String,
    student_id: String,
    environment: Option<QueryEnvironment>,
) -> AppResult<Value> {
    plugin_access(&window, QUESTION_PLUGIN_ID)?;
    validate_id(&task_id, "task_id")?;
    validate_id(&student_id, "student_id")?;
    request(
        &context,
        environment.unwrap_or_default(),
        TaskEndpoint::Resources,
        vec![
            ("task_id", task_id),
            ("student_id", student_id),
            ("list_type", "1".into()),
            ("wrong_tag", "0".into()),
        ],
    )
    .await
}

fn report_params(
    task_id: String,
    student_id: String,
    resource_id: String,
) -> AppResult<Vec<(&'static str, String)>> {
    validate_id(&task_id, "task_id")?;
    validate_id(&student_id, "student_id")?;
    validate_id(&resource_id, "resource_id")?;
    Ok(vec![
        ("task_id", task_id),
        ("student_id", student_id),
        ("resource_id", resource_id),
        ("retrain", "0".into()),
    ])
}

#[tauri::command]
pub async fn task_study_report(
    window: WebviewWindow,
    context: State<'_, AppContext>,
    task_id: String,
    student_id: String,
    resource_id: String,
    environment: Option<QueryEnvironment>,
) -> AppResult<Value> {
    plugin_access(&window, QUESTION_PLUGIN_ID)?;
    let params = report_params(task_id, student_id, resource_id)?;
    request(
        &context,
        environment.unwrap_or_default(),
        TaskEndpoint::StudyReport,
        params,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_endpoints_follow_environment() {
        assert_eq!(
            endpoint(QueryEnvironment::Test, TaskEndpoint::BaseInfo),
            "https://api.ebag-test.readboy.com/ai-learning/api/v2/taskCenterNew/getTaskBaseInfo"
        );
        assert_eq!(
            endpoint(QueryEnvironment::Production, TaskEndpoint::GradeDetail),
            "https://api.ebag.readboy.com/ai-learning/api/v2/taskCenterNew/gradeOfDetail"
        );
        assert!(validate_id("4145898830494307", "task_id").is_ok());
        assert!(validate_id("1&class_id=2", "task_id").is_err());
    }

    #[test]
    fn student_report_uses_selected_student_and_resource_without_rewriting_auth_identity() {
        assert_eq!(endpoint(QueryEnvironment::Test, TaskEndpoint::Resources), "https://api.ebag-test.readboy.com/ai-learning/api/v2/taskCenterNew/getResourceByTaskId");
        assert_eq!(
            endpoint(QueryEnvironment::Production, TaskEndpoint::StudyReport),
            "https://api.ebag.readboy.com/ai-learning/api/v2/taskCenterNew/taskStudyReport"
        );
        let params = report_params(
            "4145898830494307".into(),
            "9007199254740993".into(),
            "8007199254740993".into(),
        )
        .unwrap();
        assert_eq!(
            params,
            vec![
                ("task_id", "4145898830494307".into()),
                ("student_id", "9007199254740993".into()),
                ("resource_id", "8007199254740993".into()),
                ("retrain", "0".into())
            ]
        );
        assert!(report_params("1".into(), "2&user_id=3".into(), "4".into()).is_err());
    }

    #[test]
    fn class_and_student_ids_retain_precision() {
        let value = read_response(StatusCode::OK, r#"{"code":1,"data":{"class_info":[{"id":18446744073709551615}],"student_id":91458988304943071,"score_rate":0.85}}"#, "").unwrap();
        assert_eq!(value["data"]["class_info"][0]["id"], "18446744073709551615");
        assert_eq!(value["data"]["student_id"], "91458988304943071");
        assert_eq!(value["data"]["score_rate"], 0.85);
    }

    #[test]
    fn task_failures_show_details_without_tokens() {
        let error = read_response(StatusCode::OK, r#"{"code":0,"msg":"expired abc-secret","token":"abc-secret","trace_id":"trace-example"}"#, "abc-secret").unwrap_err();
        assert!(
            error.contains("业务码 0")
                && error.contains("trace-example")
                && error.contains("expired")
        );
        assert!(!error.contains("abc-secret"));
        assert!(read_response(StatusCode::OK, r#"{"code":10000,"data":{}}"#, "").is_err());
        assert!(
            read_response(StatusCode::UNAUTHORIZED, "login required", "")
                .unwrap_err()
                .contains("401")
        );
        assert!(
            read_response(StatusCode::OK, "<html>gateway failure</html>", "")
                .unwrap_err()
                .contains("gateway failure")
        );
    }
}
