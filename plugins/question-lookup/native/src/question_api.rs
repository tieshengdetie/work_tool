use crate::{
    contract::{QueryEnvironment, QuestionLookup},
    models::AppResult,
};
use reqwest::Client;
use serde_json::Value;
use std::time::Duration;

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

pub async fn question_api_lookup(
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
