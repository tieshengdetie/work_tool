use crate::{changed, commands::plugin_access, models::{AppResult, CALENDAR_PLUGIN_ID}, AppContext};
use chrono::{Datelike, NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, State, WebviewWindow};

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    id: String,
    date: String,
    title: String,
    time: String,
    end_time: String,
    notes: String,
}
pub fn storage_key(date: &str) -> AppResult<String> {
    let parsed = NaiveDate::parse_from_str(date, "%Y-%m-%d").map_err(|_| "日程日期无效")?;
    if !(1901..=2100).contains(&parsed.year()) || parsed.format("%Y-%m-%d").to_string() != date {
        return Err("日程日期超出范围或格式无效".into());
    }
    Ok(format!("schedules.{}", parsed.format("%Y-%m")))
}
fn validate(event: &Schedule, date: &str) -> AppResult<()> {
    if event.date != date || event.id.is_empty() || event.id.len() > 100 {
        return Err("日程编号或日期无效".into());
    }
    if event.title.trim().is_empty() || event.title.chars().count() > 120 || event.notes.chars().count() > 2000 {
        return Err("请填写日程标题（最多120字），备注最多2000字".into());
    }
    for time in [&event.time, &event.end_time] {
        if !time.is_empty() && (time.len() != 5 || NaiveTime::parse_from_str(time, "%H:%M").is_err()) {
            return Err("日程时间格式应为 HH:mm".into());
        }
    }
    if !event.end_time.is_empty() && (event.time.is_empty() || event.end_time <= event.time) {
        return Err("结束时间必须晚于开始时间；跨天日程请分日期填写".into());
    }
    Ok(())
}
pub fn update(value: Value, date: &str, expected: Option<&Schedule>, event: Option<&Schedule>) -> AppResult<Value> {
    storage_key(date)?;
    let target = event.or(expected).ok_or("请选择要修改的日程")?;
    validate(target, date)?;
    if let Some(old) = expected {
        validate(old, date)?;
        if old.id != target.id { return Err("不能修改日程编号".into()); }
    }
    let mut events: Vec<Schedule> = if value.is_null() { vec![] } else {
        serde_json::from_value(value).map_err(|_| "已保存的日程数据格式无效，请勿覆盖")?
    };
    let existing = events.iter().position(|item| item.id == target.id);
    if existing.map(|index| &events[index]) != expected {
        return Err("该日程已在其他窗口或设备修改，请重新载入后再操作".into());
    }
    if let Some(index) = existing { events.remove(index); }
    if let Some(event) = event { events.push(event.clone()); }
    events.sort_by(|a, b| (&a.date, &a.time, &a.id).cmp(&(&b.date, &b.time, &b.id)));
    let result = serde_json::to_value(events).map_err(|_| "无法保存日程")?;
    if result.to_string().len() > 1024 * 1024 { return Err("本月日程过多，请先清理旧日程".into()); }
    Ok(result)
}
#[tauri::command]
pub async fn calendar_update_schedule(
    app: AppHandle, window: WebviewWindow, context: State<'_, AppContext>,
    date: String, expected: Option<Schedule>, event: Option<Schedule>,
) -> AppResult<Value> {
    plugin_access(&window, CALENDAR_PLUGIN_ID)?;
    let key = storage_key(&date)?;
    let _guard = context.mutation.lock().await;
    let uses_database = context.local.lock().await.has_connection("app");
    let result = if uses_database {
        context.databases.lock().await.calendar_update_schedule(&key, &date, expected.as_ref(), event.as_ref()).await?
    } else {
        let mut local = context.local.lock().await;
        let value = update(local.plugin_get(CALENDAR_PLUGIN_ID, &key), &date, expected.as_ref(), event.as_ref())?;
        local.plugin_set(CALENDAR_PLUGIN_ID, &key, value.clone())?;
        value
    };
    changed(&app);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn event(id: &str, date: &str) -> Schedule {
        Schedule { id: id.into(), date: date.into(), title: "项目会议".into(), time: "09:30".into(), end_time: "10:00".into(), notes: "会议室A".into() }
    }
    #[test]
    fn create_edit_delete_preserve_other_schedules_and_reject_stale_edits() {
        let a = event("a", "2026-11-13"); let b = event("b", "2026-11-14");
        let value = update(Value::Null, &a.date, None, Some(&a)).unwrap();
        let value = update(value, &b.date, None, Some(&b)).unwrap();
        let mut edited = a.clone(); edited.title = "更新会议".into();
        let value = update(value, &a.date, Some(&a), Some(&edited)).unwrap();
        assert!(update(value.clone(), &a.date, Some(&a), None).is_err());
        assert!(update(value.clone(), &b.date, None, Some(&b)).is_err());
        let value = update(value, &edited.date, Some(&edited), None).unwrap();
        assert_eq!(value, serde_json::to_value(vec![b]).unwrap());
    }
    #[test]
    fn validates_real_dates_times_and_text_and_preserves_corrupt_data() {
        assert!(storage_key("2026-02-29").is_err());
        assert!(storage_key("2026-2-1").is_err());
        assert_eq!(storage_key("2024-02-29").unwrap(), "schedules.2024-02");
        let mut item = event("a", "2026-11-13");
        item.end_time = "08:00".into(); assert!(validate(&item, &item.date).is_err());
        item.time = "25:00".into(); assert!(validate(&item, &item.date).is_err());
        item.time.clear(); item.end_time.clear(); assert!(validate(&item, &item.date).is_ok());
        assert!(update(serde_json::json!({"bad":true}), &item.date, None, Some(&item)).is_err());
        item.title = " ".into(); assert!(validate(&item, &item.date).is_err());
    }
    #[test]
    fn local_schedule_and_company_preference_survive_reopening() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = crate::local::LocalStore::open(directory.path().into()).unwrap();
        let item = event("a", "2026-11-13");
        let key = storage_key(&item.date).unwrap();
        let value = update(store.plugin_get(CALENDAR_PLUGIN_ID, &key), &item.date, None, Some(&item)).unwrap();
        store.plugin_set(CALENDAR_PLUGIN_ID, &key, value.clone()).unwrap();
        store.plugin_set(CALENDAR_PLUGIN_ID, "preferences", serde_json::json!({"showCompanyRest":false})).unwrap();
        let reopened = crate::local::LocalStore::open(directory.path().into()).unwrap();
        assert_eq!(reopened.plugin_get(CALENDAR_PLUGIN_ID, &key), value);
        assert_eq!(reopened.plugin_get(CALENDAR_PLUGIN_ID, "preferences")["showCompanyRest"], false);
    }
}
