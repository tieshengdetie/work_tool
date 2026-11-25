use crate::{contract::QueryEnvironment, models::AppResult};
use serde::{Deserialize, Serialize};
use url::Url;

pub(crate) const JUDGE_PATH: &str = "/v2/recognize/machine/Judge/public";

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct QuestionEndpoints {
    pub question: String,
    pub student_image: String,
    pub task_base_info: String,
    pub task_grade_detail: String,
    pub task_resources: String,
    pub task_study_report: String,
    pub machine_judge: String,
    pub auth_origin: String,
}

impl QuestionEndpoints {
    pub fn defaults(environment: QueryEnvironment) -> Self {
        let (api, origin, image_service) = match environment {
            QueryEnvironment::Test => (
                "https://api.ebag-test.readboy.com",
                "https://ebag-test.readboy.com",
                "homework-refactor",
            ),
            QueryEnvironment::Production => (
                "https://api.ebag.readboy.com",
                "https://ebag.readboy.com",
                "smart-homework-machine",
            ),
        };
        let tasks = format!("{api}/ai-learning/api/v2/taskCenterNew");
        Self {
            question: format!("{api}/dream-qwen/v1/recognize/GetStudentSingleQuestionData"),
            student_image: format!("{api}/{image_service}/v1/correct/student-src-url"),
            task_base_info: format!("{tasks}/getTaskBaseInfo"),
            task_grade_detail: format!("{tasks}/gradeOfDetail"),
            task_resources: format!("{tasks}/getResourceByTaskId"),
            task_study_report: format!("{tasks}/taskStudyReport"),
            machine_judge: format!("http://localhost:8993{JUDGE_PATH}"),
            auth_origin: origin.into(),
        }
    }

    pub fn validated(self, defaults: &Self) -> AppResult<Self> {
        let mut result = Self {
            question: address(&self.question, &defaults.question, "题目数据查询")?,
            student_image: address(&self.student_image, &defaults.student_image, "学生作答图")?,
            task_base_info: address(
                &self.task_base_info,
                &defaults.task_base_info,
                "任务基础信息",
            )?,
            task_grade_detail: address(
                &self.task_grade_detail,
                &defaults.task_grade_detail,
                "任务学生列表",
            )?,
            task_resources: address(
                &self.task_resources,
                &defaults.task_resources,
                "学生作答资源",
            )?,
            task_study_report: address(
                &self.task_study_report,
                &defaults.task_study_report,
                "作答报告",
            )?,
            machine_judge: address(&self.machine_judge, &defaults.machine_judge, "重新批改")?,
            auth_origin: address(&self.auth_origin, &defaults.auth_origin, "认证请求 Origin")?,
        };
        let origin = parse_address(&result.auth_origin)?;
        if origin.path() != "/" {
            return Err("认证请求 Origin 只能填写协议、主机和端口".into());
        }
        result.auth_origin = origin.origin().ascii_serialization();
        Ok(result)
    }
}

fn address(value: &str, fallback: &str, label: &str) -> AppResult<String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(fallback.to_owned());
    }
    parse_address(value)
        .map(|url| url.to_string())
        .map_err(|error| format!("{label}：{error}"))
}

pub(crate) fn parse_address(value: &str) -> AppResult<Url> {
    let url = Url::parse(value).map_err(|_| "请输入完整的 HTTP 或 HTTPS 地址")?;
    if value.len() > 2048
        || !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("地址仅支持 HTTP/HTTPS，且不能包含账号、查询参数或片段".into());
    }
    Ok(url)
}
