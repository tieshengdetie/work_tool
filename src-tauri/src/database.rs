use crate::{
    models::{
        AppResult, DatabaseInput, DatabaseStatus, HistoryItem, QueryEnvironment, QuestionLookup,
        SharedState,
    },
    query::validate_query,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{DateTime, Utc};
use futures_util::TryStreamExt;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use sqlx::{
    mysql::{MySqlConnectOptions, MySqlPoolOptions, MySqlRow, MySqlSslMode},
    Column, ConnectOptions, Connection, MySqlPool, Row, TypeInfo, ValueRef,
};
use std::{collections::BTreeMap, time::Duration};

pub struct DatabaseManager {
    pub pools: BTreeMap<String, MySqlPool>,
    pub status: DatabaseStatus,
}
impl Default for DatabaseManager {
    fn default() -> Self {
        Self {
            pools: BTreeMap::new(),
            status: DatabaseStatus::default(),
        }
    }
}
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
pub async fn migrate(pool: &MySqlPool, database: &str) -> AppResult<()> {
    let mut connection = pool.acquire().await.map_err(db_error)?;
    let digest = format!("{:x}", Sha256::digest(database.as_bytes()));
    let lock = format!("worktool:{}", &digest[..40]);
    let acquired: Option<i64> = sqlx::query_scalar("SELECT GET_LOCK(?, 10)")
        .bind(&lock)
        .fetch_one(&mut *connection)
        .await
        .map_err(db_error)?;
    if acquired != Some(1) {
        return Err("另一个客户端正在初始化数据库，请稍后重试".into());
    }
    let result = async {
        sqlx::query("CREATE TABLE IF NOT EXISTS wt_migrations (version INT PRIMARY KEY, applied_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP)").execute(&mut *connection).await?;
        let version: Option<i64> = sqlx::query_scalar("SELECT MAX(version) FROM wt_migrations").fetch_one(&mut *connection).await?;
        if version.unwrap_or(0) > 1 { return Ok(false); }
        if version.unwrap_or(0) < 1 {
            for statement in [
                "CREATE TABLE IF NOT EXISTS wt_favorites (plugin_id VARCHAR(100) COLLATE utf8mb4_bin PRIMARY KEY, created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP) CHARACTER SET utf8mb4",
                "CREATE TABLE IF NOT EXISTS wt_plugin_data (plugin_id VARCHAR(100) COLLATE utf8mb4_bin NOT NULL, data_key VARCHAR(100) COLLATE utf8mb4_bin NOT NULL, value JSON NOT NULL, updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP, PRIMARY KEY(plugin_id, data_key)) CHARACTER SET utf8mb4",
                "CREATE TABLE IF NOT EXISTS wt_history (id BIGINT UNSIGNED AUTO_INCREMENT PRIMARY KEY, plugin_id VARCHAR(100) NOT NULL, action VARCHAR(255) NOT NULL, created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP, INDEX idx_created(created_at)) CHARACTER SET utf8mb4",
                "INSERT IGNORE INTO wt_migrations (version) VALUES (1)",
            ] { sqlx::query(statement).execute(&mut *connection).await?; }
        }
        Ok::<bool, sqlx::Error>(true)
    }.await;
    let _ = sqlx::query("SELECT RELEASE_LOCK(?)")
        .bind(&lock)
        .execute(&mut *connection)
        .await;
    match result.map_err(db_error)? {
        true => Ok(()),
        false => Err("数据库版本较新，请先更新应用".into()),
    }
}
impl DatabaseManager {
    pub async fn replace(&mut self, scope: String, pool: MySqlPool) {
        if let Some(old) = self.pools.insert(scope.clone(), pool) {
            old.close().await;
        }
        if scope == "app" {
            self.status = DatabaseStatus {
                connected: true,
                message: "应用数据库已连接".into(),
            };
        }
    }
    pub async fn remove(&mut self, scope: &str) {
        if let Some(pool) = self.pools.remove(scope) {
            pool.close().await;
        }
        if scope == "app" {
            self.status = DatabaseStatus::default();
        }
    }
    pub fn app_pool(&self) -> AppResult<MySqlPool> {
        self.pools
            .get("app")
            .cloned()
            .ok_or("请先配置并连接应用默认数据库".into())
    }
    pub async fn check(&mut self) -> AppResult<()> {
        let pool = self.app_pool()?;
        match sqlx::query("SELECT 1").execute(&pool).await {
            Ok(_) => {
                self.status.connected = true;
                self.status.message = "应用数据库已连接".into();
                Ok(())
            }
            Err(error) => {
                self.status.connected = false;
                self.status.message = "数据库连接中断，需要保存数据的操作已暂停".into();
                Err(db_error(error))
            }
        }
    }
    pub async fn shared(&mut self) -> AppResult<SharedState> {
        self.check().await?;
        let pool = self.app_pool()?;
        let favorites = sqlx::query_scalar::<_, String>("SELECT plugin_id FROM wt_favorites")
            .fetch_all(&pool)
            .await
            .map_err(db_error)?;
        let rows = sqlx::query("SELECT id, plugin_id, action, DATE_FORMAT(created_at, '%Y-%m-%dT%H:%i:%sZ') AS created_at FROM wt_history ORDER BY id DESC LIMIT 30").fetch_all(&pool).await.map_err(db_error)?;
        let mut history = Vec::new();
        for row in rows {
            history.push(HistoryItem {
                id: row.try_get("id").map_err(db_error)?,
                plugin_id: row.try_get("plugin_id").map_err(db_error)?,
                action: row.try_get("action").map_err(db_error)?,
                created_at: row.try_get("created_at").map_err(db_error)?,
            });
        }
        Ok(SharedState { favorites, history })
    }
    pub async fn favorite(&mut self, id: &str, value: bool) -> AppResult<()> {
        self.check().await?;
        sqlx::query(if value {
            "INSERT IGNORE INTO wt_favorites (plugin_id) VALUES (?)"
        } else {
            "DELETE FROM wt_favorites WHERE plugin_id = ?"
        })
        .bind(id)
        .execute(&self.app_pool()?)
        .await
        .map_err(db_error)?;
        Ok(())
    }
    pub async fn record(&mut self, id: &str) -> AppResult<()> {
        self.check().await?;
        sqlx::query("INSERT INTO wt_history (plugin_id, action) VALUES (?, '打开工具')")
            .bind(id)
            .execute(&self.app_pool()?)
            .await
            .map_err(db_error)?;
        Ok(())
    }
    pub async fn get(&mut self, id: &str, key: &str) -> AppResult<Value> {
        self.check().await?;
        let result: Option<sqlx::types::Json<Value>> = sqlx::query_scalar(
            "SELECT value FROM wt_plugin_data WHERE plugin_id = ? AND data_key = ?",
        )
        .bind(id)
        .bind(key)
        .fetch_optional(&self.app_pool()?)
        .await
        .map_err(db_error)?;
        Ok(result.map(|v| v.0).unwrap_or(Value::Null))
    }
    pub async fn calendar_update_schedule(
        &mut self, key: &str, date: &str,
        expected: Option<&crate::calendar_schedule::Schedule>, event: Option<&crate::calendar_schedule::Schedule>,
    ) -> AppResult<Value> {
        self.check().await?;
        let pool = self.app_pool()?;
        let mut tx = pool.begin().await.map_err(db_error)?;
        // 先确保月份行存在，再锁行，避免两台设备同时新增时覆盖彼此的日程。
        sqlx::query("INSERT IGNORE INTO wt_plugin_data (plugin_id, data_key, value) VALUES ('calendar', ?, JSON_ARRAY())")
            .bind(key).execute(&mut *tx).await.map_err(db_error)?;
        let current: sqlx::types::Json<Value> = sqlx::query_scalar(
            "SELECT value FROM wt_plugin_data WHERE plugin_id = 'calendar' AND data_key = ? FOR UPDATE",
        ).bind(key).fetch_one(&mut *tx).await.map_err(db_error)?;
        let result = crate::calendar_schedule::update(current.0, date, expected, event)?;
        sqlx::query("UPDATE wt_plugin_data SET value = ? WHERE plugin_id = 'calendar' AND data_key = ?")
            .bind(sqlx::types::Json(&result)).bind(key).execute(&mut *tx).await.map_err(db_error)?;
        tx.commit().await.map_err(db_error)?;
        Ok(result)
    }
    pub async fn set(&mut self, id: &str, key: &str, value: Value) -> AppResult<()> {
        if value.to_string().len() > 1024 * 1024 {
            return Err("单条插件数据不能超过 1 兆字节".into());
        }
        self.check().await?;
        sqlx::query("INSERT INTO wt_plugin_data (plugin_id, data_key, value) VALUES (?, ?, ?) ON DUPLICATE KEY UPDATE value = VALUES(value)")
            .bind(id).bind(key).bind(sqlx::types::Json(value)).execute(&self.app_pool()?).await.map_err(db_error)?;
        Ok(())
    }
    pub async fn external_query(&self, id: &str, sql: &str) -> AppResult<Vec<Value>> {
        let statement = validate_query(sql)?;
        let pool = self
            .pools
            .get(&format!("plugin:{id}"))
            .ok_or("请先在插件设置中配置外部数据源")?;
        let mut connection = pool.acquire().await.map_err(db_error)?;
        // 查询取消或超时后不复用连接，避免遗留事务和会话设置。
        connection.close_on_drop();
        let query = async {
            sqlx::query("SET SESSION MAX_EXECUTION_TIME = 5000")
                .execute(&mut *connection)
                .await
                .map_err(db_error)?;
            sqlx::query("SET SESSION sql_select_limit = 200")
                .execute(&mut *connection)
                .await
                .map_err(db_error)?;
            sqlx::query("SET TRANSACTION READ ONLY")
                .execute(&mut *connection)
                .await
                .map_err(db_error)?;
            let mut transaction = connection.begin().await.map_err(db_error)?;
            let mut rows = sqlx::query(&statement).fetch(&mut *transaction);
            let mut result = Vec::new();
            let mut size = 0;
            while let Some(row) = rows.try_next().await.map_err(db_error)? {
                let value = row_json(&row)?;
                size += value.to_string().len();
                if size > 1024 * 1024 {
                    return Err("查询结果超过 1 兆字节，请减少字段或缩小范围".into());
                }
                result.push(value);
                if result.len() == 200 {
                    break;
                }
            }
            drop(rows);
            transaction.rollback().await.map_err(db_error)?;
            Ok(result)
        };
        tokio::time::timeout(Duration::from_secs(7), query)
            .await
            .map_err(|_| "查询已超时，请缩小查询范围")?
    }

    pub async fn question_lookup(
        &self,
        question_id: &str,
        scan_req_id: Option<&str>,
        target: Option<&str>,
        environment: QueryEnvironment,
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
        let pool = self
            .pools
            .get(environment.database_scope())
            .ok_or(match environment {
                QueryEnvironment::Test => "请先在连接设置中配置测试环境数据库",
                QueryEnvironment::Production => "请先在连接设置中配置正式环境数据库",
            })?;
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
}
fn row_json(row: &MySqlRow) -> AppResult<Value> {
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
