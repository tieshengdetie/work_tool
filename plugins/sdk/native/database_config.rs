use crate::models::AppResult;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseInput {
    pub host: String,
    pub port: u16,
    pub user: String,
    #[serde(default)]
    pub password: Option<String>,
    pub database: String,
    pub tls: bool,
}
impl DatabaseInput {
    pub fn validate(&self) -> AppResult<()> {
        if self.host.trim().is_empty()
            || self.host.len() > 255
            || self.port == 0
            || self.user.trim().is_empty()
            || self.user.len() > 128
            || self.database.trim().is_empty()
            || self.database.len() > 256
            || self.password.as_ref().is_some_and(|s| s.len() > 4096)
        {
            return Err("连接信息格式不正确，请检查地址、端口、用户名和数据库名称".into());
        }
        Ok(())
    }
    pub fn profile(&self) -> DatabaseProfile {
        DatabaseProfile {
            host: self.host.clone(),
            port: self.port,
            user: self.user.clone(),
            database: self.database.clone(),
            tls: self.tls,
            has_password: self.password.as_ref().is_some_and(|s| !s.is_empty()),
        }
    }
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseProfile {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub database: String,
    pub tls: bool,
    pub has_password: bool,
}
