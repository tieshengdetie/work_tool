use super::{installed, launch, Service};
use crate::{clipboard, commands, models::AppResult, windows, AppContext};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{AppHandle, Manager, WebviewWindow};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

pub struct Store {
    path: PathBuf,
    data: Mutex<Data>,
}
#[derive(Default)]
struct Data {
    settings: Settings,
    registered: Option<Shortcut>,
    error: String,
}
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    value: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutStatus {
    value: Option<String>,
    error: String,
}

impl Store {
    pub fn open(directory: &Path) -> Self {
        let path = directory.join("screenshot-shortcut.json");
        let data = match fs::read(&path) {
            Ok(raw) => match serde_json::from_slice(&raw) {
                Ok(settings) => Data {
                    settings,
                    ..Data::default()
                },
                Err(_) => Data {
                    error: "截图快捷键配置无法读取，请重新录入".into(),
                    ..Data::default()
                },
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Data::default(),
            Err(_) => Data {
                error: "无法读取截图快捷键配置，请检查文件权限".into(),
                ..Data::default()
            },
        };
        Self {
            path,
            data: Mutex::new(data),
        }
    }

    fn status(&self) -> ShortcutStatus {
        let data = self.data.lock().unwrap();
        ShortcutStatus {
            value: data.settings.value.clone(),
            error: data.error.clone(),
        }
    }
}

pub fn conflicts(app: &AppHandle, shortcut: Shortcut) -> bool {
    installed(app).is_some()
        && same_shortcut(
            app.state::<Store>()
                .data
                .lock()
                .unwrap()
                .settings
                .value
                .as_deref(),
            shortcut,
        )
}

fn same_shortcut(value: Option<&str>, shortcut: Shortcut) -> bool {
    value.and_then(|value| windows::parse_shortcut(value).ok()) == Some(shortcut)
}

fn register(app: &AppHandle, shortcut: Shortcut) -> AppResult<()> {
    app.global_shortcut()
        .on_shortcut(shortcut, move |app, _, event| {
            if event.state() != ShortcutState::Pressed
                || windows::captured_shortcut(app, &shortcut.to_string())
            {
                return;
            }
            if installed(app).is_none()
                || app.state::<Store>().data.lock().unwrap().registered != Some(shortcut)
                || app
                    .state::<Service>()
                    .state
                    .lock()
                    .unwrap()
                    .active
                    .is_some()
            {
                return;
            }
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) = launch(&app, false).await {
                    rfd::AsyncMessageDialog::new()
                        .set_title("WorkTool 截图")
                        .set_description(error)
                        .set_level(rfd::MessageLevel::Warning)
                        .show()
                        .await;
                }
            });
        })
        .map_err(|_| "无法注册截图快捷键，可能已被其他应用占用".into())
}

pub async fn installation_changed(app: &AppHandle) {
    let context = app.state::<AppContext>();
    let _guard = context.mutation.lock().await;
    let store = app.state::<Store>();
    let (value, old) = {
        let data = store.data.lock().unwrap();
        (data.settings.value.clone(), data.registered)
    };
    if installed(app).is_none() {
        if let Some(old) = old {
            if app.global_shortcut().unregister(old).is_ok() {
                store.data.lock().unwrap().registered = None;
            }
        }
        return;
    }
    let Some(value) = value else { return };
    let launcher = context.local.lock().await.preferences().shortcut;
    let result = windows::parse_shortcut(&value).and_then(|shortcut| {
        if Some(shortcut) == old {
            return Ok(shortcut);
        }
        if same_shortcut(Some(&launcher), shortcut)
            || clipboard::conflicts_with_launcher(app, shortcut)
            || app.global_shortcut().is_registered(shortcut)
        {
            return Err("截图快捷键与 WorkTool 中的其他快捷键冲突，请重新录入".into());
        }
        register(app, shortcut)?;
        Ok(shortcut)
    });
    let mut data = store.data.lock().unwrap();
    match result {
        Ok(shortcut) => {
            data.registered = Some(shortcut);
            data.error.clear();
        }
        Err(error) => data.error = error,
    }
}

#[tauri::command]
pub fn screenshot_shortcut(app: AppHandle, window: WebviewWindow) -> AppResult<ShortcutStatus> {
    commands::settings_only(&window)?;
    Ok(app.state::<Store>().status())
}

#[tauri::command]
pub async fn save_screenshot_shortcut(
    app: AppHandle,
    window: WebviewWindow,
    value: Option<String>,
) -> AppResult<ShortcutStatus> {
    commands::settings_only(&window)?;
    let context = app.state::<AppContext>();
    let _guard = context.mutation.lock().await;
    if installed(&app).is_none() {
        return Err("请安装并启用官方截图插件".into());
    }
    let launcher = context.local.lock().await.preferences().shortcut;
    let store = app.state::<Store>();
    let old = store.data.lock().unwrap().registered;
    let next = value.as_deref().map(windows::parse_shortcut).transpose()?;
    let new_registration = next.filter(|next| Some(*next) != old);
    if let Some(next) = next {
        if same_shortcut(Some(&launcher), next)
            || clipboard::conflicts_with_launcher(&app, next)
            || (new_registration.is_some() && app.global_shortcut().is_registered(next))
        {
            return Err("组合键与 WorkTool 中的其他快捷键冲突".into());
        }
    }
    if let Some(next) = new_registration {
        register(&app, next)?;
    }
    let settings = Settings { value };
    if let Err(error) = persist(&store.path, &settings) {
        if let Some(next) = new_registration {
            let _ = app.global_shortcut().unregister(next);
        }
        return Err(error);
    }
    {
        let mut data = store.data.lock().unwrap();
        data.settings = settings;
        data.registered = next;
        data.error.clear();
    }
    if let Some(old) = old.filter(|old| Some(*old) != next) {
        let _ = app.global_shortcut().unregister(old);
    }
    crate::changed(&app);
    Ok(store.status())
}

fn persist(path: &Path, settings: &Settings) -> AppResult<()> {
    super::atomic_write(
        path,
        &serde_json::to_vec(settings).map_err(|_| "无法保存截图快捷键")?,
    )
    .map_err(|_| "无法保存截图快捷键，请检查配置目录权限后重试".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_parsed_shortcuts_and_accepts_unassigned() {
        let shortcut = windows::parse_shortcut("Ctrl+Shift+S").unwrap();
        assert!(same_shortcut(Some("Shift+Control+KeyS"), shortcut));
        assert!(!same_shortcut(Some("Control+S"), shortcut));
        assert!(!same_shortcut(None, shortcut));
    }
}
