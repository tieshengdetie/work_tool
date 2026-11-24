use crate::{
    contract::QuestionLookup,
    models::AppResult,
    mysql::{db_error, row_json},
};

pub async fn question_lookup(
    pool: &sqlx::MySqlPool,
    question_id: &str,
    scan_req_id: Option<&str>,
    target: Option<&str>,
) -> AppResult<QuestionLookup> {
    if question_id.is_empty() || !question_id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("question_id 必须是数字".into());
    }
    let scan = scan_req_id.filter(|value| !value.is_empty());
    if scan.is_some_and(|value| !value.bytes().all(|byte| byte.is_ascii_digit())) {
        return Err("scan_req_id 必须是数字".into());
    }
    let target = target.unwrap_or("both");
    if !matches!(target, "processed" | "judge" | "both") {
        return Err("查询类型不正确".into());
    }
    if target == "judge" && scan.is_none() {
        return Err("查询 judge_req_resps 前请填写 scan_req_id".into());
    }
    let processed = if target != "judge" {
        let processed_rows = sqlx::query(
            "SELECT * FROM processed_data WHERE question_id = CAST(? AS UNSIGNED) LIMIT 200",
        )
        .bind(question_id)
        .fetch_all(pool)
        .await
        .map_err(|error| format!("查询 processed_data 失败：{}", db_error(error)))?;
        processed_rows
            .iter()
            .map(row_json)
            .collect::<AppResult<Vec<_>>>()
            .map_err(|error| format!("读取 processed_data 结果失败：{error}"))?
    } else {
        Vec::new()
    };
    // processed_data is independent of scan_req_id. Only query judge_req_resps
    // when the user supplied both identifiers.
    let resolved_scan = scan.map(str::to_owned);
    let judge_rows = if target != "processed" {
        let scan = scan.ok_or("查询 judge_req_resps 前请填写 scan_req_id")?;
        sqlx::query("SELECT * FROM judge_req_resps WHERE question_id = CAST(? AS UNSIGNED) AND scan_req_id = CAST(? AS UNSIGNED) ORDER BY id DESC LIMIT 200")
                .bind(question_id).bind(scan).fetch_all(pool).await.map_err(|error| format!("查询 judge_req_resps 失败：{}", db_error(error)))?
    } else {
        Vec::new()
    };
    let judge = judge_rows
        .iter()
        .map(row_json)
        .collect::<AppResult<Vec<_>>>()
        .map_err(|error| format!("读取 judge_req_resps 结果失败：{error}"))?;
    Ok(QuestionLookup {
        question_id: question_id.to_owned(),
        scan_req_id: resolved_scan,
        processed,
        judge,
    })
}
