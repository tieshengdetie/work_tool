use crate::models::AppResult;
use std::path::PathBuf;
use tauri::WebviewWindow;

#[cfg(windows)]
#[path = "windows.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;

#[cfg(target_os = "macos")]
pub(crate) use platform::read_png;
#[cfg(target_os = "macos")]
pub use platform::{capture_target, init_observer, last_external_target, sequence, Target};
#[cfg(target_os = "macos")]
use platform::{drag_native, paste_target};

#[cfg(windows)]
pub use platform::{capture_target, sequence, Target};
#[cfg(windows)]
use platform::{drag_native, paste_native, restore_native};
#[cfg(windows)]
pub fn init_observer() {}
#[cfg(windows)]
pub fn last_external_target() -> Option<(std::time::Duration, Target)> {
    None
}

#[cfg(not(any(windows, target_os = "macos")))]
#[derive(Clone)]
pub struct Target;
#[cfg(not(any(windows, target_os = "macos")))]
pub fn init_observer() {}
#[cfg(not(any(windows, target_os = "macos")))]
pub fn capture_target() -> Option<Target> {
    None
}
#[cfg(not(any(windows, target_os = "macos")))]
pub fn last_external_target() -> Option<(std::time::Duration, Target)> {
    None
}
#[cfg(not(any(windows, target_os = "macos")))]
pub fn sequence() -> i64 {
    -1
}
#[cfg(not(any(windows, target_os = "macos")))]
fn restore_native(_: &Target) -> bool {
    false
}
#[cfg(not(any(windows, target_os = "macos")))]
fn paste_native(_: &Target) -> bool {
    false
}
#[cfg(not(any(windows, target_os = "macos")))]
fn drag_native(_: &WebviewWindow, _: DragData) -> AppResult<()> {
    Err("当前平台无法拖出此格式".into())
}

pub enum DragData {
    Files(Vec<PathBuf>),
    Image(Vec<u8>),
}

pub async fn paste(window: &WebviewWindow, target: Option<Target>, expected: i64) -> AppResult<()> {
    let target = target
        .or_else(|| last_external_target().map(|(_, target)| target))
        .ok_or("找不到可验证的原窗口")?;
    #[cfg(target_os = "macos")]
    {
        paste_target(window, &target, expected).await
    }
    #[cfg(not(target_os = "macos"))]
    {
        window.hide().map_err(|_| "无法收起剪贴板窗口")?;
        if !restore_native(&target) {
            let _ = window.show();
            return Err("无法恢复原窗口焦点或缺少系统授权".into());
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        if sequence() != expected || !paste_native(&target) {
            let _ = window.show();
            return Err("窗口焦点或剪贴板发生变化，或系统阻止了粘贴".into());
        }
        Ok(())
    }
}

pub async fn drag(window: WebviewWindow, data: DragData) -> AppResult<()> {
    let (send, receive) = tokio::sync::oneshot::channel();
    window
        .clone()
        .run_on_main_thread(move || {
            let _ = send.send(drag_native(&window, data));
        })
        .map_err(|_| "无法启动原生拖拽")?;
    receive.await.map_err(|_| "原生拖拽已结束")?
}
