use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const QUESTION_PLUGIN_ID: &str = "question-lookup";
pub type AppResult<T> = Result<T, String>;
pub use crate::question_contract::{QueryEnvironment, StudentApiCredentials};

pub use crate::database_config::{DatabaseInput, DatabaseProfile};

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
pub fn assert_scope(scope: &str) -> AppResult<()> {
    if scope == "app"
        || scope == QueryEnvironment::Production.database_scope()
        || scope
            .strip_prefix("plugin:")
            .is_some_and(crate::registry::valid_id)
    {
        Ok(())
    } else {
        Err("未知的连接范围".into())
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
        assert!(assert_scope("plugin:example-notes").is_ok());
        assert!(assert_scope("plugin:../unknown").is_err());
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
