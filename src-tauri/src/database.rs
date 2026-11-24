pub use crate::mysql::connect;
use crate::mysql::{db_error, row_json};
use crate::{
    models::{AppResult, DatabaseStatus, HistoryItem, SharedState},
    query::validate_query,
};
use futures_util::TryStreamExt;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Acquire, MySqlPool, Row};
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
    pub async fn clear_plugin_data(&mut self, id: &str) -> AppResult<()> {
        self.check().await?;
        sqlx::query("DELETE FROM wt_plugin_data WHERE plugin_id = ?")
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
    pub async fn compare_and_set(
        &mut self,
        id: &str,
        key: &str,
        expected: Value,
        value: Value,
    ) -> AppResult<bool> {
        self.check().await?;
        let pool = self.app_pool()?;
        let mut transaction = pool.begin().await.map_err(db_error)?;
        // Materialize the key before locking so two writers can also compare against an absent value.
        sqlx::query("INSERT IGNORE INTO wt_plugin_data (plugin_id, data_key, value) VALUES (?, ?, CAST('null' AS JSON))")
            .bind(id).bind(key).execute(&mut *transaction).await.map_err(db_error)?;
        let current: sqlx::types::Json<Value> = sqlx::query_scalar(
            "SELECT value FROM wt_plugin_data WHERE plugin_id = ? AND data_key = ? FOR UPDATE",
        )
        .bind(id)
        .bind(key)
        .fetch_one(&mut *transaction)
        .await
        .map_err(db_error)?;
        if current.0 != expected {
            transaction.rollback().await.map_err(db_error)?;
            return Ok(false);
        }
        sqlx::query("UPDATE wt_plugin_data SET value = ? WHERE plugin_id = ? AND data_key = ?")
            .bind(sqlx::types::Json(value))
            .bind(id)
            .bind(key)
            .execute(&mut *transaction)
            .await
            .map_err(db_error)?;
        transaction.commit().await.map_err(db_error)?;
        Ok(true)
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
}
