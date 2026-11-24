use crate::models::AppResult;
use serde::{Deserialize, Serialize};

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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionLookup {
    pub question_id: String,
    pub scan_req_id: Option<String>,
    pub processed: Vec<serde_json::Value>,
    pub judge: Vec<serde_json::Value>,
}
