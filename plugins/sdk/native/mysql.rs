use crate::models::{AppResult, DatabaseInput};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{DateTime, Utc};
use serde_json::{json, Map, Value};
use sqlx::{
    mysql::{MySqlConnectOptions, MySqlPoolOptions, MySqlRow, MySqlSslMode},
    Column, ConnectOptions, MySqlPool, Row, TypeInfo, ValueRef,
};
use std::time::Duration;

pub fn db_error(error: sqlx::Error) -> String {
    match error {
        sqlx::Error::Database(error) => {
            if let Some(mysql) = error.try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>() {
                match mysql.number() {
                    1045 => "账号或密码错误，或账号没有连接权限".into(),
                    1049 => "数据库不存在，请先创建数据库".into(),
                    1044 | 1142 | 1227 => "账号权限不足，请检查对应数据库的授权".into(),
                    3024 => "查询超过执行时间限制，请缩小查询范围".into(),
                    number => format!("数据库错误（{number}）：{}", mysql.message()),
                }
            } else {
                format!("数据库操作失败：{error}")
            }
        }
        sqlx::Error::ColumnDecode { index, source } => {
            format!("数据库字段 `{index}` 数据格式无法解析：{source}")
        }
        sqlx::Error::ColumnNotFound(index) => format!("数据库返回结果缺少字段：{index}"),
        sqlx::Error::Io(_) | sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed => {
            "数据库无法连接，请检查地址、端口、网络和服务状态".into()
        }
        sqlx::Error::Tls(_) => "加密连接或证书验证失败，请检查服务器证书".into(),
        error => format!("数据库操作失败，请检查连接和数据格式：{error}"),
    }
}
pub async fn connect(config: &DatabaseInput) -> AppResult<MySqlPool> {
    config.validate()?;
    let options = MySqlConnectOptions::new()
        .host(config.host.trim())
        .port(config.port)
        .username(config.user.trim())
        .password(config.password.as_deref().unwrap_or(""))
        .database(config.database.trim())
        .charset("utf8mb4")
        .collation("utf8mb4_unicode_ci")
        .ssl_mode(if config.tls {
            MySqlSslMode::VerifyIdentity
        } else {
            MySqlSslMode::Disabled
        })
        .disable_statement_logging();
    let future = MySqlPoolOptions::new()
        .max_connections(3)
        .min_connections(0)
        .acquire_timeout(Duration::from_secs(6))
        .idle_timeout(Duration::from_secs(30))
        .after_connect(|connection, _meta| {
            Box::pin(async move {
                sqlx::query("SET time_zone = '+00:00'")
                    .execute(&mut *connection)
                    .await?;
                Ok(())
            })
        })
        .connect_with(options);
    tokio::time::timeout(Duration::from_secs(8), future)
        .await
        .map_err(|_| "数据库连接超时，请检查网络和服务状态")?
        .map_err(db_error)
}
pub fn row_json(row: &MySqlRow) -> AppResult<Value> {
    let mut object = Map::new();
    for column in row.columns() {
        let index = column.ordinal();
        let raw = row.try_get_raw(index).map_err(db_error)?;
        let value = if raw.is_null() {
            Value::Null
        } else {
            match column.type_info().name() {
                "TINYINT" | "SMALLINT" | "MEDIUMINT" | "INT" | "BIGINT" => {
                    let n: i64 = row.try_get(index).map_err(db_error)?;
                    if n.unsigned_abs() > 9_007_199_254_740_991 {
                        json!(n.to_string())
                    } else {
                        json!(n)
                    }
                }
                "TINYINT UNSIGNED" | "SMALLINT UNSIGNED" | "MEDIUMINT UNSIGNED"
                | "INT UNSIGNED" | "BIGINT UNSIGNED" => {
                    let n: u64 = row.try_get(index).map_err(db_error)?;
                    if n > 9_007_199_254_740_991 {
                        json!(n.to_string())
                    } else {
                        json!(n)
                    }
                }
                "FLOAT" => json!(row.try_get::<f32, _>(index).map_err(db_error)?),
                "DOUBLE" => json!(row.try_get::<f64, _>(index).map_err(db_error)?),
                "DECIMAL" => json!(row
                    .try_get::<sqlx::types::BigDecimal, _>(index)
                    .map_err(db_error)?
                    .to_string()),
                "JSON" => match row.try_get::<sqlx::types::Json<Value>, _>(index) {
                    Ok(value) => value.0,
                    Err(_) => {
                        let text: String = row.try_get(index).map_err(db_error)?;
                        serde_json::from_str(&text).unwrap_or(Value::String(text))
                    }
                },
                "DATE" => json!(row
                    .try_get::<chrono::NaiveDate, _>(index)
                    .map_err(db_error)?
                    .to_string()),
                "DATETIME" => json!(row
                    .try_get::<chrono::NaiveDateTime, _>(index)
                    .map_err(db_error)?
                    .to_string()),
                "TIMESTAMP" => json!(row
                    .try_get::<DateTime<Utc>, _>(index)
                    .map_err(db_error)?
                    .to_rfc3339()),
                "TIME" => json!(row
                    .try_get::<chrono::NaiveTime, _>(index)
                    .map_err(db_error)?
                    .to_string()),
                "BINARY" | "VARBINARY" | "BLOB" | "TINYBLOB" | "MEDIUMBLOB" | "LONGBLOB"
                | "BIT" => {
                    json!({ "encoding": "base64", "data": STANDARD.encode(row.try_get::<Vec<u8>, _>(index).map_err(db_error)?) })
                }
                _ => json!(row.try_get::<String, _>(index).map_err(db_error)?),
            }
        };
        // 重复列名保留首列，其余按序号后缀保留，避免悄悄覆盖查询结果。
        let mut name = column.name().to_owned();
        if object.contains_key(&name) {
            name = format!("{name}_{}", index + 1);
        }
        object.insert(name, value);
    }
    Ok(Value::Object(object))
}
