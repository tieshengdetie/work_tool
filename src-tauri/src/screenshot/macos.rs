use super::{Display, WindowRegion};
use crate::models::AppResult;
use image::RgbaImage;
use std::ffi::c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NativeDisplay {
    id: u32,
    pixel_width: u32,
    pixel_height: u32,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}
extern "C" {
    fn wt_screenshot_displays(output: *mut NativeDisplay, capacity: usize) -> usize;
    fn wt_screenshot_window_regions(output: *mut WindowRegion, capacity: usize) -> usize;
    fn wt_screenshot_capture(
        displays: *const NativeDisplay,
        count: usize,
        buffers: *const *mut u8,
    ) -> i32;
    fn wt_screenshot_place(
        window: *mut c_void,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        overlay: bool,
    );
    fn wt_screenshot_drag(window: *mut c_void);
    fn wt_screenshot_cursor(x: *mut f64, y: *mut f64);
}

pub fn window_regions() -> Vec<WindowRegion> {
    let mut regions = vec![WindowRegion::default(); 512];
    let count = unsafe { wt_screenshot_window_regions(regions.as_mut_ptr(), regions.len()) };
    regions.truncate(count);
    regions
}

pub fn cursor(_: &tauri::AppHandle) -> Option<tauri::PhysicalPosition<f64>> {
    let (mut x, mut y) = (0.0, 0.0);
    unsafe { wt_screenshot_cursor(&mut x, &mut y) };
    Some(tauri::PhysicalPosition::new(x, y))
}

pub fn displays(_: &tauri::AppHandle) -> AppResult<Vec<Display>> {
    let mut items = [NativeDisplay::default(); 64];
    let count = unsafe { wt_screenshot_displays(items.as_mut_ptr(), items.len()) };
    if count == 0 || count > items.len() {
        return Err("无法读取显示器布局".into());
    }
    Ok(items[..count]
        .iter()
        .map(|display| Display {
            id: display.id,
            x: display.x,
            y: display.y,
            width: display.width,
            height: display.height,
            scale: f64::from(display.pixel_width) / display.width,
            pixel_width: display.pixel_width,
            pixel_height: display.pixel_height,
        })
        .collect())
}

pub fn capture(displays: &[Display]) -> AppResult<Vec<RgbaImage>> {
    let descriptors: Vec<_> = displays
        .iter()
        .map(|display| NativeDisplay {
            id: display.id,
            pixel_width: display.pixel_width,
            pixel_height: display.pixel_height,
            x: display.x,
            y: display.y,
            width: display.width,
            height: display.height,
        })
        .collect();
    let mut images: Vec<_> = displays
        .iter()
        .map(|display| RgbaImage::new(display.pixel_width, display.pixel_height))
        .collect();
    let buffers: Vec<_> = images.iter_mut().map(|image| image.as_mut_ptr()).collect();
    match unsafe { wt_screenshot_capture(descriptors.as_ptr(), descriptors.len(), buffers.as_ptr()) } {
        0 => Ok(images),
        1 => Err("请在「系统设置 → 隐私与安全性 → 屏幕录制」（部分版本为「屏幕与系统音频录制」）中允许 WorkTool，然后退出并重新打开 WorkTool，再发起截图。".into()),
        _ => Err("无法采集显示器画面，请切回桌面后重试".into()),
    }
}

pub fn place(
    window: &tauri::WebviewWindow,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    overlay: bool,
) -> tauri::Result<()> {
    let handle = window.ns_window()?;
    // AppKit accepts desktop points. Converting absolute positions with the target
    // screen's scale would shift screens whose backing scale differs from the primary.
    unsafe { wt_screenshot_place(handle, x, y, width, height, overlay) };
    Ok(())
}

pub fn start_dragging(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    let handle = window.ns_window()?;
    unsafe { wt_screenshot_drag(handle) };
    Ok(())
}
