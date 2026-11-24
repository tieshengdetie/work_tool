use crate::{models::AppResult, windows};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Serialize;
#[cfg(any(target_os = "macos", windows))]
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager, WebviewWindow};

#[cfg(any(target_os = "macos", windows))]
const ICON_SIZE: u32 = 96;
const MAX_ICON_BATCH: usize = 16;

#[cfg(target_os = "macos")]
#[path = "installed_apps/macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "installed_apps/windows.rs"]
mod platform;
#[cfg(not(any(target_os = "macos", windows)))]
mod platform {
    use super::{AppResult, InstalledApp};

    pub fn scan() -> AppResult<Vec<InstalledApp>> {
        Ok(Vec::new())
    }

    pub fn open(_location: &str) -> AppResult<()> {
        Err("当前平台暂不支持打开本机应用".into())
    }

    pub fn icon(_location: &str) -> Option<Vec<u8>> {
        None
    }
}

#[derive(Clone, Serialize)]
pub struct InstalledApp {
    id: String,
    name: String,
    aliases: Vec<String>,
    #[serde(skip)]
    location: String,
}

impl InstalledApp {
    #[cfg(any(target_os = "macos", windows))]
    fn new(location: String, name: String, mut aliases: Vec<String>) -> Self {
        let id = format!("{:x}", Sha256::digest(location.as_bytes()));
        let name = name.trim().to_owned();
        aliases.retain(|alias| !alias.is_empty() && alias != &name);
        aliases.sort();
        aliases.dedup();
        Self {
            id,
            name,
            aliases,
            location,
        }
    }
}

#[derive(Default)]
pub struct InstalledApps(Mutex<Option<Snapshot>>);

struct Snapshot {
    scanned_at: Instant,
    apps: Vec<InstalledApp>,
}

impl InstalledApps {
    fn list(&self) -> AppResult<Vec<InstalledApp>> {
        let mut cached = self.0.lock().map_err(|_| "本机应用索引不可用")?;
        if let Some(snapshot) = cached.as_ref() {
            if snapshot.scanned_at.elapsed() < Duration::from_secs(10) {
                return Ok(snapshot.apps.clone());
            }
        }
        let mut apps = platform::scan()?;
        let mut seen = HashSet::new();
        apps.retain(|app| seen.insert(app.id.clone()));
        apps.sort_by_cached_key(|app| (app.name.to_lowercase(), app.id.clone()));
        *cached = Some(Snapshot {
            scanned_at: Instant::now(),
            apps: apps.clone(),
        });
        Ok(apps)
    }

    fn open(&self, id: &str) -> AppResult<()> {
        let location = self
            .0
            .lock()
            .map_err(|_| "本机应用索引不可用")?
            .as_ref()
            .and_then(|snapshot| snapshot.apps.iter().find(|app| app.id == id))
            .map(|app| app.location.clone())
            .ok_or("应用已不在搜索结果中，请重新搜索")?;
        platform::open(&location)
    }

    fn icons(&self, ids: &[String]) -> AppResult<HashMap<String, String>> {
        let locations: Vec<_> = {
            let cached = self.0.lock().map_err(|_| "本机应用索引不可用")?;
            cached
                .iter()
                .flat_map(|snapshot| &snapshot.apps)
                .filter(|app| ids.contains(&app.id))
                .map(|app| (app.id.clone(), app.location.clone()))
                .collect()
        };
        Ok(locations
            .into_iter()
            .filter_map(|(id, location)| {
                let png = platform::icon(&location)?;
                Some((
                    id,
                    format!("data:image/png;base64,{}", STANDARD.encode(png)),
                ))
            })
            .collect())
    }
}

#[tauri::command]
pub async fn list_installed_apps(
    app: AppHandle,
    window: WebviewWindow,
) -> AppResult<Vec<InstalledApp>> {
    if window.label() != "launcher" {
        return Err("请在启动器搜索本机应用".into());
    }
    tauri::async_runtime::spawn_blocking(move || app.state::<InstalledApps>().list())
        .await
        .map_err(|_| "读取本机应用列表失败")?
}

#[tauri::command]
pub async fn installed_app_icons(
    app: AppHandle,
    window: WebviewWindow,
    ids: Vec<String>,
) -> AppResult<HashMap<String, String>> {
    if window.label() != "launcher" || ids.len() > MAX_ICON_BATCH {
        return Err("无法读取本机应用图标".into());
    }
    tauri::async_runtime::spawn_blocking(move || app.state::<InstalledApps>().icons(&ids))
        .await
        .map_err(|_| "读取本机应用图标失败")?
}

#[tauri::command]
pub async fn open_installed_app(
    app: AppHandle,
    window: WebviewWindow,
    id: String,
) -> AppResult<()> {
    if window.label() != "launcher" {
        return Err("请在启动器打开本机应用".into());
    }
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || handle.state::<InstalledApps>().open(&id))
        .await
        .map_err(|_| "打开本机应用失败")??;
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || windows::dismiss_launcher(&handle));
    Ok(())
}
