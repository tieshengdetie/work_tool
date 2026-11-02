use crate::{
    commands::plugin_access,
    models::*,
    student_images::{error_details, response_excerpt},
};
use reqwest::{redirect::Policy, Client, Url};
use serde_json::Value;
use std::time::Duration;
use tauri::WebviewWindow;

fn endpoint(host: &str) -> AppResult<Url> {
    let mut url =
        Url::parse(host.trim()).map_err(|_| "请输入完整的 http:// 或 https:// host 地址")?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(
            "host 仅支持 HTTP/HTTPS 地址和可选的路径前缀，不包含账号、查询参数或片段".into(),
        );
    }
    let prefix = url.path().trim_end_matches('/');
    let path = if prefix.ends_with("/v2/recognize/machine/Judge/public") {
        prefix.to_owned()
    } else {
        format!("{prefix}/v2/recognize/machine/Judge/public")
    };
    url.set_path(&path);
    Ok(url)
}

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

#[tauri::command]
pub async fn machine_judge(
    window: WebviewWindow,
    host: String,
    request_json: String,
) -> AppResult<Value> {
    plugin_access(&window, QUESTION_PLUGIN_ID)?;
    let endpoint = endpoint(&host)?;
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
        .post(endpoint.clone())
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
    fn preserves_prefix_and_rejects_credentials() {
        assert_eq!(
            endpoint("http://localhost:8993").unwrap().as_str(),
            "http://localhost:8993/v2/recognize/machine/Judge/public"
        );
        assert_eq!(
            endpoint("https://example.com/dream-qwen/").unwrap().path(),
            "/dream-qwen/v2/recognize/machine/Judge/public"
        );
        assert_eq!(
            endpoint("https://example.com/v2/recognize/machine/Judge/public")
                .unwrap()
                .path(),
            "/v2/recognize/machine/Judge/public"
        );
        for host in [
            "file:///tmp/x",
            "https://user:password@example.com",
            "https://example.com?token=secret",
        ] {
            assert!(endpoint(host).is_err());
        }
    }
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
