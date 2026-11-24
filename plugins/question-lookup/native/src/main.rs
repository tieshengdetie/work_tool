#[allow(dead_code)]
mod contract;
#[path = "../../../sdk/native/database_config.rs"]
#[allow(dead_code)]
mod database_config;
mod machine_judge;
#[path = "../../../sdk/native/mysql.rs"]
mod mysql;
mod question_api;
mod question_database;
mod student_images;
mod task_queries;
mod models {
    pub use crate::database_config::DatabaseInput;
    pub type AppResult<T> = Result<T, String>;
}

use contract::{QueryEnvironment, StudentApiCredentials};
use models::AppResult;
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use std::io::{BufRead, Write};

#[derive(Deserialize)]
struct Request {
    version: u32,
    operation: String,
    args: Value,
}
fn arg<T: DeserializeOwned>(args: &Value, name: &str) -> AppResult<T> {
    serde_json::from_value(args.get(name).cloned().unwrap_or(Value::Null))
        .map_err(|_| format!("参数无效：{name}"))
}
async fn execute(request: Request) -> AppResult<Value> {
    if request.version != 1 {
        return Err("工作进程协议版本不兼容".into());
    }
    let args = &request.args;
    match request.operation.as_str() {
        "machine_judge" => {
            return machine_judge::machine_judge(arg(args, "host")?, arg(args, "requestJson")?)
                .await
        }
        "question_query" => {
            let question: String = arg(args, "questionId")?;
            let scan: Option<String> = arg(args, "scanReqId")?;
            let target: Option<String> = arg(args, "target")?;
            let environment =
                arg::<Option<QueryEnvironment>>(args, "environment")?.unwrap_or_default();
            let result = if let Some(config) =
                arg::<Option<database_config::DatabaseInput>>(args, "database")?
            {
                let pool = mysql::connect(&config).await?;
                tokio::time::timeout(
                    std::time::Duration::from_secs(12),
                    question_database::question_lookup(
                        &pool,
                        question.trim(),
                        scan.as_deref(),
                        target.as_deref(),
                    ),
                )
                .await
                .map_err(|_| "数据库查询超时")??
            } else {
                question_api::question_api_lookup(
                    question.trim(),
                    scan.as_deref(),
                    target.as_deref().unwrap_or("both"),
                    environment,
                )
                .await?
            };
            return Ok(json!(result));
        }
        _ => {}
    }
    let environment: Option<QueryEnvironment> = arg(args, "environment")?;
    let credentials: StudentApiCredentials = arg(args, "credentials")?;
    match request.operation.as_str() {
        "student_image_query" => {
            student_images::student_image_query(
                &credentials,
                arg(args, "scanReqId")?,
                arg(args, "homeworkId")?,
                environment,
            )
            .await
        }
        "task_base_info" => {
            task_queries::task_base_info(&credentials, arg(args, "taskId")?, environment).await
        }
        "task_grade_detail" => {
            task_queries::task_grade_detail(
                &credentials,
                arg(args, "taskId")?,
                arg(args, "classId")?,
                arg(args, "classType")?,
                arg(args, "studentName")?,
                environment,
            )
            .await
        }
        "task_resources" => {
            task_queries::task_resources(
                &credentials,
                arg(args, "taskId")?,
                arg(args, "studentId")?,
                environment,
            )
            .await
        }
        "task_study_report" => {
            task_queries::task_study_report(
                &credentials,
                arg(args, "taskId")?,
                arg(args, "studentId")?,
                arg(args, "resourceId")?,
                environment,
            )
            .await
        }
        _ => Err("未知的题目查询操作".into()),
    }
}
fn main() -> std::io::Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let mut output = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        if line.len() > 36 * 1024 * 1024 {
            break;
        }
        let result: AppResult<Value> = match serde_json::from_str(&line) {
            Ok(request) => runtime.block_on(execute(request)),
            Err(_) => Err("工作进程请求格式无效".into()),
        };
        let response = match result {
            Ok(data) => json!({ "ok": true, "data": data }),
            Err(error) => json!({ "ok": false, "error": error }),
        };
        serde_json::to_writer(&mut output, &response)?;
        writeln!(output)?;
        output.flush()?;
    }
    Ok(())
}
