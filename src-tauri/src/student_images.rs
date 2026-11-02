use crate::{commands::plugin_access, models::*, AppContext};
use reqwest::{header::HeaderValue, redirect::Policy, Client, StatusCode};
use serde_json::{json, Value};
use std::{error::Error, time::Duration};
use tauri::{State, WebviewWindow};

fn endpoint(environment: QueryEnvironment) -> (&'static str, &'static str, &'static str) {
    match environment {
        QueryEnvironment::Test => (
            "https://api.ebag-test.readboy.com/homework-refactor/v1/correct/student-src-url",
            "https://ebag-test.readboy.com",
            "https://ebag-test.readboy.com/",
        ),
        QueryEnvironment::Production => (
            "https://api.ebag.readboy.com/smart-homework-machine/v1/correct/student-src-url",
            "https://ebag.readboy.com",
            "https://ebag.readboy.com/",
        ),
    }
}

#[tauri::command]
pub async fn student_api_profile(
    window: WebviewWindow,
    context: State<'_, AppContext>,
    environment: Option<QueryEnvironment>,
) -> AppResult<Value> {
    plugin_access(&window, QUESTION_PLUGIN_ID)?;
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

#[tauri::command]
pub async fn save_student_api(
    window: WebviewWindow,
    context: State<'_, AppContext>,
    mut input: StudentApiCredentials,
    environment: Option<QueryEnvironment>,
) -> AppResult<()> {
    plugin_access(&window, QUESTION_PLUGIN_ID)?;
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

fn validate_id(value: &str, name: &str) -> AppResult<()> {
    if value.is_empty() || value.len() > 20 || !value.bytes().all(|c| c.is_ascii_digit()) {
        return Err(format!("{name} 必须是 1～20 位数字"));
    }
    Ok(())
}

// 避免接口中的大整数题目编号跨过 JS 桥接后丢失精度。
fn stringify_ids(value: &mut Value) {
    match value {
        Value::Object(object) => {
            for (key, child) in object {
                if key.ends_with("_id") && child.is_number() {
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

fn hide_token(text: &str, token: &str) -> String {
    if token.is_empty() {
        return text.to_owned();
    }
    let escaped = serde_json::to_string(token).unwrap_or_default();
    let escaped = escaped
        .get(1..escaped.len().saturating_sub(1))
        .unwrap_or_default();
    let text = text.replace(token, "[已隐藏]");
    if escaped.is_empty() {
        text
    } else {
        text.replace(escaped, "[已隐藏]")
    }
}

fn redact_response(value: &mut Value, token: &str) {
    match value {
        Value::Object(object) => {
            for (key, child) in object {
                let key = key.to_ascii_lowercase().replace(['_', '-'], "");
                if key.contains("token")
                    || key.contains("password")
                    || matches!(
                        key.as_str(),
                        "authorization" | "cookie" | "setcookie" | "secret" | "apikey"
                    )
                {
                    *child = Value::String("[已隐藏]".into());
                } else {
                    redact_response(child, token);
                }
            }
        }
        Value::Array(items) => items
            .iter_mut()
            .for_each(|item| redact_response(item, token)),
        Value::String(text) => *text = hide_token(text, token),
        _ => {}
    }
}

pub(crate) fn response_excerpt(text: &str, token: &str) -> String {
    let text = match serde_json::from_str::<Value>(text) {
        Ok(mut value) => {
            redact_response(&mut value, token);
            serde_json::to_string_pretty(&value).unwrap_or_default()
        }
        Err(_) => hide_token(text, token),
    };
    if text.trim().is_empty() {
        return "（空响应）".into();
    }
    // 先隐藏凭据再截断，防止令牌恰好跨过截断位置。
    let excerpt: String = text.chars().take(8000).collect();
    if text.chars().count() > 8000 {
        format!("{excerpt}\n…（响应内容过长，已截断）")
    } else {
        excerpt
    }
}

fn payload_error(message: &str, payload: &Value, token: &str) -> String {
    format!(
        "{}\n响应内容：\n{}",
        hide_token(message, token),
        response_excerpt(&payload.to_string(), token)
    )
}

pub(crate) fn error_details(error: &(dyn Error + 'static), token: &str) -> String {
    let mut messages = vec![error.to_string()];
    let mut source = error.source();
    while let Some(cause) = source {
        let message = cause.to_string();
        if messages.last() != Some(&message) {
            messages.push(message);
        }
        source = cause.source();
    }
    hide_token(&messages.join("\n原因："), token)
}

fn read_payload(mut payload: Value, token: &str) -> AppResult<Value> {
    if payload.get("code").and_then(Value::as_i64) != Some(10000) {
        let code = payload
            .get("code")
            .map(Value::to_string)
            .unwrap_or_else(|| "未知".into());
        let message = payload
            .get("msg")
            .and_then(Value::as_str)
            .unwrap_or("接口未返回成功结果");
        let trace = payload
            .get("trace_id")
            .and_then(Value::as_str)
            .unwrap_or("");
        return Err(payload_error(
            &format!(
                "学生作答图查询失败（业务码 {code}）：{}{}",
                hide_token(message, token),
                if trace.is_empty() {
                    String::new()
                } else {
                    format!("；追踪编号：{trace}")
                }
            ),
            &payload,
            token,
        ));
    }
    if !payload.get("data").is_some_and(Value::is_object) {
        return Err(payload_error("接口响应缺少 data 数据对象", &payload, token));
    }
    stringify_ids(&mut payload);
    Ok(payload)
}

fn read_response(status: StatusCode, body: &str, token: &str) -> AppResult<Value> {
    if !status.is_success() {
        return Err(format!(
            "学生作答图接口返回 HTTP {status}{}\n响应内容：\n{}",
            if matches!(status.as_u16(), 401 | 403) {
                "，请检查当前环境的接口令牌和权限"
            } else {
                ""
            },
            response_excerpt(body, token),
        ));
    }
    let payload: Value = serde_json::from_str(body).map_err(|error| {
        format!(
            "接口响应不是有效的 JSON（HTTP {status}）：{error}\n响应内容：\n{}",
            response_excerpt(body, token),
        )
    })?;
    read_payload(payload, token).map_err(|message| format!("HTTP {status}\n{message}"))
}

#[tauri::command]
pub async fn student_image_query(
    window: WebviewWindow,
    context: State<'_, AppContext>,
    scan_req_id: String,
    homework_id: String,
    environment: Option<QueryEnvironment>,
) -> AppResult<Value> {
    plugin_access(&window, QUESTION_PLUGIN_ID)?;
    validate_id(&scan_req_id, "scan_req_id")?;
    validate_id(&homework_id, "homework_id")?;
    let environment = environment.unwrap_or_default();
    let (endpoint, origin, referer) = endpoint(environment);
    let credentials = context
        .local
        .lock()
        .await
        .student_api(environment)?
        .ok_or("请先在本页配置当前环境的接口认证信息")?;
    credentials.validate()?;
    let detailed_error = |message: String| {
        format!(
        "请求环境：{}\n请求地址：{endpoint}\n查询参数：scan_req_id={scan_req_id}，homework_id={homework_id}，mode=0\n请求平台：{}\n{message}",
        match environment { QueryEnvironment::Test => "测试环境", QueryEnvironment::Production => "正式环境" },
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
        .map_err(|error| {
            detailed_error(format!(
                "无法初始化接口客户端：\n{}",
                error_details(&error, &credentials.token)
            ))
        })?;
    let response = client
        .get(endpoint)
        .query(&[
            ("scan_req_id", scan_req_id.as_str()),
            ("homework_id", homework_id.as_str()),
            ("mode", "0"),
        ])
        .header("accept", "application/json")
        .header("origin", origin)
        .header("referer", referer)
        .header("platform", &credentials.platform)
        .header("token", token)
        .header("user_id", &credentials.user_id)
        .header("user_type", &credentials.user_type)
        .send()
        .await
        .map_err(|error| {
            let summary = if error.is_timeout() {
                "接口请求超时"
            } else if error.is_connect() {
                "无法连接学生作答图接口"
            } else {
                "学生作答图接口请求失败"
            };
            detailed_error(format!(
                "{summary}：\n{}",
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn http_errors_include_server_details_and_redact_nested_credentials() {
        let body = json!({"code": 40301, "message": "access denied secret-token", "trace_id": "trace-123",
            "data": {"authorization": "Bearer another-secret", "refresh_token": "other-token", "password": "private-password", "reason": "permission missing"}}).to_string();
        let error = read_response(StatusCode::FORBIDDEN, &body, "secret-token").unwrap_err();
        for detail in [
            "HTTP 403",
            "40301",
            "access denied",
            "trace-123",
            "permission missing",
        ] {
            assert!(error.contains(detail), "missing {detail}: {error}");
        }
        for secret in [
            "secret-token",
            "another-secret",
            "other-token",
            "private-password",
        ] {
            assert!(!error.contains(secret));
        }
    }

    #[test]
    fn non_json_empty_and_invalid_success_responses_show_actual_content() {
        let error = read_response(
            StatusCode::BAD_GATEWAY,
            "<html>upstream connection refused</html>",
            "secret",
        )
        .unwrap_err();
        assert!(error.contains("HTTP 502"));
        assert!(error.contains("upstream connection refused"));
        assert!(read_response(StatusCode::SERVICE_UNAVAILABLE, "", "secret")
            .unwrap_err()
            .contains("空响应"));
        let error =
            read_response(StatusCode::OK, "invalid JSON from upstream", "secret").unwrap_err();
        assert!(error.contains("不是有效的 JSON"));
        assert!(error.contains("invalid JSON from upstream"));
        let error = read_response(
            StatusCode::OK,
            r#"{"code":10000,"data":null,"message":"result not ready"}"#,
            "secret",
        )
        .unwrap_err();
        assert!(error.contains("result not ready"));
    }

    #[test]
    fn business_errors_preserve_other_message_fields_and_trace_without_leaking_tokens() {
        let body = json!({"code": 20001, "error": {"message": "homework missing"}, "trace_id": "trace-secret"}).to_string();
        let error = read_response(StatusCode::OK, &body, "secret").unwrap_err();
        assert!(error.contains("HTTP 200"));
        assert!(error.contains("20001"));
        assert!(error.contains("homework missing"));
        assert!(!error.contains("secret"));
    }

    #[test]
    fn error_chain_keeps_underlying_connection_cause() {
        #[derive(Debug)]
        struct ConnectionError(std::io::Error);
        impl std::fmt::Display for ConnectionError {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "connection failed")
            }
        }
        impl Error for ConnectionError {
            fn source(&self) -> Option<&(dyn Error + 'static)> {
                Some(&self.0)
            }
        }
        let error = ConnectionError(std::io::Error::other(
            "certificate verify failed secret-token",
        ));
        let details = error_details(&error, "secret-token");
        assert!(details.contains("connection failed"));
        assert!(details.contains("certificate verify failed"));
        assert!(!details.contains("secret-token"));
    }

    #[test]
    fn response_excerpt_is_unicode_safe_and_redacts_before_truncating() {
        let text = format!("{}secret-token{}", "错".repeat(7998), "误".repeat(100));
        let excerpt = response_excerpt(&text, "secret-token");
        assert!(!excerpt.contains("secret"));
        assert!(excerpt.contains("已截断"));
        let token = r#"quote"slash\token"#;
        let escaped = serde_json::to_string(token).unwrap();
        let malformed = format!("{{invalid: {escaped}");
        assert!(!response_excerpt(&malformed, token).contains("slash"));
    }
    #[test]
    fn production_uses_smart_homework_machine_and_test_keeps_homework_refactor() {
        let test = endpoint(QueryEnvironment::Test);
        let production = endpoint(QueryEnvironment::Production);
        assert_eq!(
            production.0,
            "https://api.ebag.readboy.com/smart-homework-machine/v1/correct/student-src-url"
        );
        assert_eq!(production.1, "https://ebag.readboy.com");
        assert_eq!(production.2, "https://ebag.readboy.com/");
        assert_eq!(
            test.0,
            "https://api.ebag-test.readboy.com/homework-refactor/v1/correct/student-src-url"
        );
        assert_eq!(test.1.replace("-test", ""), production.1);
        assert_eq!(test.2.replace("-test", ""), production.2);
    }
    #[test]
    fn handles_business_errors_and_preserves_large_ids() {
        let payload = json!({"code": 10000, "data": {"question_answer_infos": [{"question_id": 18446744073709551615_u64}]}});
        assert_eq!(
            read_payload(payload, "secret").unwrap()["data"]["question_answer_infos"][0]
                ["question_id"],
            "18446744073709551615"
        );
        let error =
            read_payload(json!({"code": 401, "msg": "expired secret"}), "secret").unwrap_err();
        assert!(!error.contains("secret"));
        assert!(read_payload(json!({"code": 10000}), "secret").is_err());
    }
    #[test]
    fn rejects_invalid_request_parameters_and_header_injection() {
        assert!(validate_id("411546849004505", "id").is_ok());
        assert!(validate_id("1&mode=1", "id").is_err());
        assert!(validate_id("", "id").is_err());
        let config = StudentApiCredentials {
            token: "token\r\nother: value".into(),
            user_id: "1".into(),
            user_type: "100".into(),
            platform: "4".into(),
        };
        assert!(config.validate().is_err());
    }
}
