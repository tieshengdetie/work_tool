use super::DragData;
use crate::models::AppResult;
use std::{
    ffi::{c_int, c_void, CString},
    sync::Arc,
    time::Duration,
};
use tauri::WebviewWindow;

extern "C" {
    fn wt_clip_init_observer();
    fn wt_clip_sequence() -> i64;
    fn wt_clip_read_png(buffer: *mut u8, capacity: usize) -> usize;
    fn wt_clip_capture() -> usize;
    fn wt_clip_last_external(elapsed_ms: *mut u64) -> usize;
    fn wt_clip_release(target: usize);
    fn wt_clip_ensure_permission() -> bool;
    fn wt_clip_restore(target: usize) -> c_int;
    fn wt_clip_is_ready(target: usize, retry_activate: bool) -> c_int;
    fn wt_clip_paste(target: usize) -> bool;
    fn wt_clip_drag(
        window: *mut c_void,
        paths: *const *const i8,
        count: usize,
        image: *const u8,
        length: usize,
    ) -> bool;
}

struct WindowToken(usize);
impl Drop for WindowToken {
    fn drop(&mut self) {
        unsafe { wt_clip_release(self.0) }
    }
}
#[derive(Clone)]
pub struct Target(Arc<WindowToken>);

pub fn init_observer() {
    unsafe { wt_clip_init_observer() }
}

pub fn sequence() -> i64 {
    unsafe { wt_clip_sequence() }
}

pub(crate) fn read_png() -> AppResult<Option<arboard::ImageData<'static>>> {
    let length = unsafe { wt_clip_read_png(std::ptr::null_mut(), 0) };
    if length == 0 || length > 32 * super::super::history::MIB {
        return Ok(None);
    }
    let mut bytes = vec![0; length];
    if unsafe { wt_clip_read_png(bytes.as_mut_ptr(), bytes.len()) } != length {
        return Err("系统剪贴板内容已经变化".into());
    }
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some((128 * super::super::history::MIB) as u64);
    reader.limits(limits);
    let rgba = reader
        .decode()
        .map_err(|_| "无法读取剪贴板 PNG 图像")?
        .into_rgba8();
    Ok(Some(arboard::ImageData {
        width: rgba.width() as usize,
        height: rgba.height() as usize,
        bytes: std::borrow::Cow::Owned(rgba.into_raw()),
    }))
}
pub fn capture_target() -> Option<Target> {
    let token = unsafe { wt_clip_capture() };
    (token != 0).then(|| Target(Arc::new(WindowToken(token))))
}
pub fn last_external_target() -> Option<(Duration, Target)> {
    let mut elapsed_ms = u64::MAX;
    let token = unsafe { wt_clip_last_external(&mut elapsed_ms) };
    (token != 0).then(|| {
        (
            Duration::from_millis(elapsed_ms),
            Target(Arc::new(WindowToken(token))),
        )
    })
}

const ACCESSIBILITY_ERROR: &str =
    "请在 macOS「系统设置 → 隐私与安全性 → 辅助功能」中开启 WorkTool 权限";

pub async fn paste_target(
    window: &WebviewWindow,
    target: &Target,
    expected: i64,
) -> AppResult<()> {
    if !unsafe { wt_clip_ensure_permission() } {
        return Err(ACCESSIBILITY_ERROR.into());
    }
    window.hide().map_err(|_| "无法收起剪贴板窗口")?;
    match unsafe { wt_clip_restore(target.0 .0) } {
        1 => {}
        -1 => {
            let _ = window.show();
            return Err(ACCESSIBILITY_ERROR.into());
        }
        _ => {
            let _ = window.show();
            return Err("原目标窗口已关闭".into());
        }
    }

    let mut ready = false;
    for attempt in 0..20 {
        tokio::time::sleep(Duration::from_millis(25)).await;
        if sequence() != expected {
            let _ = window.show();
            return Err("剪贴板内容已发生变化".into());
        }
        match unsafe { wt_clip_is_ready(target.0 .0, attempt == 6) } {
            1 => {
                ready = true;
                break;
            }
            -1 => {
                let _ = window.show();
                return Err("原目标窗口已关闭或缺少辅助功能权限".into());
            }
            _ => {}
        }
    }
    if !ready {
        let _ = window.show();
        return Err("未能切回原窗口焦点或修饰键尚未松开".into());
    }

    // 留出短暂事件循环时间，确保目标应用完成窗口聚焦并恢复输入框光标。
    tokio::time::sleep(Duration::from_millis(40)).await;
    if sequence() != expected || !unsafe { wt_clip_paste(target.0 .0) } {
        let _ = window.show();
        return Err("窗口焦点发生变化，或系统阻止了自动粘贴".into());
    }
    Ok(())
}

pub fn drag_native(window: &WebviewWindow, data: DragData) -> AppResult<()> {
    use std::os::unix::ffi::OsStrExt;
    let window = window.ns_window().map_err(|_| "无法取得拖拽窗口")?;
    let success = match data {
        DragData::Files(paths) => {
            let paths = paths
                .iter()
                .map(|path| CString::new(path.as_os_str().as_bytes()))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| "文件路径无效")?;
            let pointers = paths.iter().map(|path| path.as_ptr()).collect::<Vec<_>>();
            unsafe {
                wt_clip_drag(
                    window,
                    pointers.as_ptr(),
                    pointers.len(),
                    std::ptr::null(),
                    0,
                )
            }
        }
        DragData::Image(png) => unsafe {
            wt_clip_drag(window, std::ptr::null(), 0, png.as_ptr(), png.len())
        },
    };
    if success {
        Ok(())
    } else {
        Err("无法开始原生拖拽，请按住鼠标左键重试".into())
    }
}
