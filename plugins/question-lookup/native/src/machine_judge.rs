use crate::{
    models::AppResult,
    student_images::{error_details, response_excerpt},
};
use reqwest::{redirect::Policy, Client};
use serde_json::Value;
use std::time::Duration;

fn request_body(text: &str) -> AppResult<&str> {
    if text.len() > 10 * 1024 * 1024 {
        return Err("RequestJson 不能超过 10 MB".into());
    }
    let value: Value =
        serde_json::from_str(text).map_err(|e| format!("RequestJson 不是有效的 JSON：{e}"))?;
    if !value.is_object() {
        return Err("RequestJson 必须是 JSON 对象".into());
    }
    // 原始文本直接发送，避免大整数经过二次编码后丢失精度。
    Ok(text)
}

fn read_response(status: reqwest::StatusCode, body: &str) -> AppResult<Value> {
    if !status.is_success() {
        return Err(format!(
            "批改接口返回 HTTP {status}\n{}",
            response_excerpt(body, "")
        ));
    }
    let value: Value = serde_json::from_str(body)
        .map_err(|e| format!("批改响应不是有效 JSON：{e}\n{}", response_excerpt(body, "")))?;
    if value.get("code").and_then(Value::as_i64) != Some(10000) {
        return Err(format!(
            "批改接口返回业务错误（HTTP {status}）\n{}",
            response_excerpt(body, "")
        ));
    }
    if !value.get("data").is_some_and(Value::is_object) {
        return Err("批改响应缺少 data 对象".into());
    }
    Ok(value)
}

pub async fn machine_judge(endpoint: &str, request_json: String) -> AppResult<Value> {
    let body = request_body(&request_json)?;
    let detail = |message: String| format!("请求地址：{endpoint}\n请求方式：POST\n{message}");
    let client = Client::builder()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| detail(error_details(&e, "")))?;
    // public 接口不读取或发送本机认证头。
    let response = client
        .post(endpoint)
        .header("content-type", "application/json")
        .body(body.to_owned())
        .send()
        .await
        .map_err(|e| detail(error_details(&e, "")))?;
    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|e| detail(error_details(&e, "")))?;
    read_response(status, &body).map_err(detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raw_request_and_server_errors_are_preserved() {
        let body = r#"{"student_id":9999999999999999999}"#;
        assert_eq!(request_body(body).unwrap(), body);
        assert!(request_body("[]").is_err());
        let error = read_response(
            reqwest::StatusCode::BAD_REQUEST,
            r#"{"msg":"invalid position","trace_id":"abc"}"#,
        )
        .unwrap_err();
        assert!(
            error.contains("400") && error.contains("invalid position") && error.contains("abc")
        );
        assert!(read_response(
            reqwest::StatusCode::OK,
            r#"{"code":10000,"data":{"judges":[]}}"#
        )
        .is_ok());
    }
}
