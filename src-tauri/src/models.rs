use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const PLUGIN_ID: &str = "workspace-check";
pub const QUESTION_PLUGIN_ID: &str = "question-lookup";
pub const CALENDAR_PLUGIN_ID: &str = "calendar";
pub const JSON_PLUGIN_ID: &str = "json-tools";
pub const AUTHENTICATOR_PLUGIN_ID: &str = "authenticator";
pub fn is_json_window(label: &str) -> bool {
    label
        .strip_prefix("plugin-json-tools-")
        .is_some_and(|suffix| {
            !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
        })
}
pub const PLUGIN_IDS: &[&str] = &[
    PLUGIN_ID,
    QUESTION_PLUGIN_ID,
    CALENDAR_PLUGIN_ID,
    JSON_PLUGIN_ID,
    AUTHENTICATOR_PLUGIN_ID,
];
pub type AppResult<T> = Result<T, String>;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueryEnvironment {
    #[default]
    Test,
    Production,
}
impl QueryEnvironment {
    pub fn database_scope(self) -> &'static str {
        match self {
            Self::Test => "plugin:question-lookup",
            Self::Production => "plugin:question-lookup:production",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudentApiCredentials {
    pub token: String,
    pub user_id: String,
    pub user_type: String,
    #[serde(default = "default_student_platform")]
    pub platform: String,
}
fn default_student_platform() -> String {
    "4".into()
}
impl StudentApiCredentials {
    pub fn validate(&self) -> AppResult<()> {
        if self.platform.is_empty()
            || self.platform.len() > 10
            || !self.platform.bytes().all(|c| c.is_ascii_digit())
        {
            return Err("platform 必须是 1～10 位数字".into());
        }
        if self.token.is_empty()
            || self.token.len() > 16000
            || !self.token.bytes().all(|c| c.is_ascii_graphic())
            || self.user_id.is_empty()
            || self.user_id.len() > 32
            || !self.user_id.bytes().all(|c| c.is_ascii_digit())
            || self.user_type.is_empty()
            || self.user_type.len() > 10
            || !self.user_type.bytes().all(|c| c.is_ascii_digit())
        {
            return Err("请检查接口令牌、用户编号和用户类型".into());
        }
        Ok(())
    }
}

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
#[derive(Clone, Serialize, Deserialize)]
pub struct Position {
    pub x: i32,
    pub y: i32,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalPreferences {
    pub shortcut: String,
    pub floating: bool,
    #[serde(default)]
    pub position: Option<Position>,
}
impl Default for LocalPreferences {
    fn default() -> Self {
        Self {
            shortcut: "CommandOrControl+Shift+Space".into(),
            floating: true,
            position: None,
        }
    }
}
#[derive(Clone, Serialize)]
pub struct DatabaseStatus {
    pub connected: bool,
    pub message: String,
}
impl Default for DatabaseStatus {
    fn default() -> Self {
        Self {
            connected: false,
            message: "尚未配置应用数据库".into(),
        }
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    pub version: String,
    pub platform: String,
    pub preferences: LocalPreferences,
    pub database: Option<DatabaseProfile>,
    pub plugin_databases: BTreeMap<String, DatabaseProfile>,
    pub stored_connections: Vec<String>,
    pub status: DatabaseStatus,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub id: u64,
    pub plugin_id: String,
    pub action: String,
    pub created_at: String,
}
#[derive(Serialize)]
pub struct SharedState {
    pub favorites: Vec<String>,
    pub history: Vec<HistoryItem>,
}
#[derive(Serialize)]
pub struct LauncherState {
    pub connected: bool,
    pub favorites: Vec<String>,
    pub recent: Vec<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionLookup {
    pub question_id: String,
    pub scan_req_id: Option<String>,
    pub processed: Vec<serde_json::Value>,
    pub judge: Vec<serde_json::Value>,
}
pub fn assert_plugin(id: &str) -> AppResult<()> {
    if PLUGIN_IDS.contains(&id) {
        Ok(())
    } else {
        Err("未知的内置插件".into())
    }
}
pub fn assert_scope(scope: &str) -> AppResult<()> {
    if scope == "app" || scope == QueryEnvironment::Production.database_scope() {
        Ok(())
    } else {
        assert_plugin(scope.strip_prefix("plugin:").ok_or("未知的连接范围")?)
    }
}
pub fn validate_storage_key(key: &str) -> AppResult<()> {
    if key.is_empty()
        || key.len() > 100
        || !key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        Err("插件数据键只能包含字母、数字、点、下划线和短横线，长度 1～100".into())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_api_credentials_default_platform_and_custom_values_survive_serialization() {
        let mut credentials: StudentApiCredentials =
            serde_json::from_str(r#"{"token":"dummy-token","userId":"123","userType":"100"}"#)
                .unwrap();
        assert_eq!(credentials.platform, "4");
        assert!(credentials.validate().is_ok());
        credentials.platform = "7".into();
        let saved = serde_json::to_vec(&credentials).unwrap();
        let restored: StudentApiCredentials = serde_json::from_slice(&saved).unwrap();
        assert_eq!(restored.platform, "7");
        assert!(restored.validate().is_ok());
        for invalid in ["", "-1", "abc", "12345678901", "4\r\nother: value"] {
            credentials.platform = invalid.into();
            assert!(credentials.validate().unwrap_err().contains("platform"));
        }
    }
    #[test]
    fn query_environments_keep_legacy_test_scope_and_reject_unknown_values() {
        assert_eq!(
            QueryEnvironment::default().database_scope(),
            "plugin:question-lookup"
        );
        assert_eq!(
            QueryEnvironment::Production.database_scope(),
            "plugin:question-lookup:production"
        );
        assert!(assert_scope(QueryEnvironment::Production.database_scope()).is_ok());
        assert!(assert_scope("plugin:workspace-check:production").is_err());
        assert!(assert_scope("plugin:question-lookup:staging").is_err());
        assert!(serde_json::from_str::<QueryEnvironment>("\"staging\"").is_err());
    }
    #[test]
    fn plugin_scope_and_storage_keys_are_restricted() {
        assert!(assert_scope("app").is_ok());
        assert!(assert_scope("plugin:workspace-check").is_ok());
        assert!(assert_plugin(CALENDAR_PLUGIN_ID).is_ok());
        assert!(assert_plugin(JSON_PLUGIN_ID).is_ok());
        assert!(assert_scope("plugin:unknown").is_err());
        assert!(validate_storage_key("settings.v1").is_ok());
        assert!(validate_storage_key("../other-plugin").is_err());
    }
    #[test]
    fn password_never_leaves_profile() {
        let config = DatabaseInput {
            host: "localhost".into(),
            port: 3306,
            user: "user".into(),
            password: Some("private-secret".into()),
            database: "db".into(),
            tls: false,
        };
        let value = serde_json::to_string(&config.profile()).unwrap();
        assert!(!value.contains("private-secret"));
        assert!(value.contains("hasPassword"));
    }
}
