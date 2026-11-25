use serde::{Deserialize, Serialize};

pub const QUESTION_PLUGIN_ID: &str = "question-lookup";
pub type AppResult<T> = Result<T, String>;
pub use crate::question_contract::{QueryEnvironment, StudentApiCredentials};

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
    #[serde(default)]
    pub double_tap_key: Option<crate::shortcut_tap::TapKey>,
}
impl Default for LocalPreferences {
    fn default() -> Self {
        Self {
            shortcut: "CommandOrControl+Shift+Space".into(),
            floating: true,
            position: None,
            double_tap_key: None,
        }
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    pub version: String,
    pub platform: String,
    pub preferences: LocalPreferences,
    pub storage_directory: String,
    pub legacy_database: bool,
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
    fn storage_keys_are_restricted() {
        assert!(validate_storage_key("settings.v1").is_ok());
        assert!(validate_storage_key("../other-plugin").is_err());
        assert!(serde_json::from_str::<QueryEnvironment>("\"staging\"").is_err());
    }
}
