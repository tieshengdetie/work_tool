use super::DragData;
use crate::models::AppResult;
use std::{
    ffi::{c_void, CString},
    sync::Arc,
};
use tauri::WebviewWindow;

extern "C" {
    fn wt_clip_sequence() -> i64;
    fn wt_clip_read_png(buffer: *mut u8, capacity: usize) -> usize;
    fn wt_clip_capture() -> usize;
    fn wt_clip_release(target: usize);
    fn wt_clip_restore(target: usize) -> bool;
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
pub fn restore_native(target: &Target) -> bool {
    unsafe { wt_clip_restore(target.0 .0) }
}
pub fn paste_native(target: &Target) -> bool {
    unsafe { wt_clip_paste(target.0 .0) }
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
