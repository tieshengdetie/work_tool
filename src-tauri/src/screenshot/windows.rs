use super::{Display, WindowRegion};
use crate::models::AppResult;
use image::RgbaImage;
use std::{ffi::c_void, ptr::null_mut};
use windows::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    Graphics::Dwm::{
        DwmFlush, DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CLOAKED,
        DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_TRANSITIONS_FORCEDISABLED,
    },
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowLongW, GetWindowRect, IsIconic, IsWindowVisible,
        SetWindowPos, GWL_EXSTYLE, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER,
        WS_EX_TRANSPARENT,
    },
};

pub fn window_regions() -> Vec<WindowRegion> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> windows_core::BOOL {
        let regions = unsafe { &mut *(data.0 as *mut Vec<WindowRegion>) };
        if let Some(region) = window_region(hwnd) {
            regions.push(region);
        }
        (regions.len() < 512).into()
    }

    let mut regions = Vec::new();
    // EnumWindows visits top-level windows in front-to-back order.
    unsafe {
        let _ = EnumWindows(
            Some(collect),
            LPARAM(std::ptr::from_mut(&mut regions) as isize),
        );
    }
    regions
}

fn window_region(hwnd: HWND) -> Option<WindowRegion> {
    let mut bounds = RECT::default();
    unsafe {
        if !IsWindowVisible(hwnd).as_bool()
            || IsIconic(hwnd).as_bool()
            || (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32) & WS_EX_TRANSPARENT.0 != 0
        {
            return None;
        }
        let mut class = [0u16; 64];
        let length = GetClassNameW(hwnd, &mut class).max(0) as usize;
        if matches!(
            String::from_utf16_lossy(&class[..length]).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return None;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            std::ptr::from_mut(&mut cloaked).cast(),
            4,
        );
        if cloaked != 0 {
            return None;
        }
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            std::ptr::from_mut(&mut bounds).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
        .is_err()
        {
            GetWindowRect(hwnd, &mut bounds).ok()?;
        }
    }
    let width = f64::from(bounds.right) - f64::from(bounds.left);
    let height = f64::from(bounds.bottom) - f64::from(bounds.top);
    (width >= 24.0 && height >= 24.0).then_some(WindowRegion {
        x: f64::from(bounds.left),
        y: f64::from(bounds.top),
        width,
        height,
    })
}

pub fn displays(app: &tauri::AppHandle) -> AppResult<Vec<Display>> {
    app.available_monitors()
        .map(|monitors| {
            monitors
                .into_iter()
                .enumerate()
                .map(|(index, monitor)| Display {
                    id: index as u32,
                    x: f64::from(monitor.position().x),
                    y: f64::from(monitor.position().y),
                    width: f64::from(monitor.size().width),
                    height: f64::from(monitor.size().height),
                    scale: monitor.scale_factor(),
                    pixel_width: monitor.size().width,
                    pixel_height: monitor.size().height,
                })
                .collect()
        })
        .map_err(|_| "无法读取显示器布局".into())
}

struct ScreenDc(HDC);
impl Drop for ScreenDc {
    fn drop(&mut self) {
        unsafe {
            ReleaseDC(None, self.0);
        }
    }
}

struct MemoryDc(HDC);
impl Drop for MemoryDc {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.0);
        }
    }
}

struct Bitmap(HGDIOBJ);
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.0);
        }
    }
}

pub fn capture(displays: &[Display]) -> AppResult<Vec<RgbaImage>> {
    let screen = ScreenDc(unsafe { GetDC(None) });
    if screen.0.is_invalid() {
        return Err("无法访问桌面，请切回桌面后重试".into());
    }
    displays
        .iter()
        .map(|display| capture_display(screen.0, display))
        .collect()
}

fn capture_display(screen: HDC, display: &Display) -> AppResult<RgbaImage> {
    let (width, height) = (display.pixel_width as i32, display.pixel_height as i32);
    let bitmap_info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels: *mut c_void = null_mut();
    unsafe {
        let bitmap = CreateDIBSection(
            Some(screen),
            &bitmap_info,
            DIB_RGB_COLORS,
            &mut pixels,
            None,
            0,
        )
        .map_err(|_| "无法分配屏幕截图缓冲区")?;
        let bitmap = Bitmap(HGDIOBJ(bitmap.0));
        let memory = MemoryDc(CreateCompatibleDC(Some(screen)));
        if pixels.is_null() || memory.0.is_invalid() {
            return Err("无法分配屏幕截图缓冲区".into());
        }
        let previous = SelectObject(memory.0, bitmap.0);
        if previous.is_invalid() {
            return Err("无法准备屏幕截图缓冲区".into());
        }
        let result = BitBlt(
            memory.0,
            0,
            0,
            width,
            height,
            Some(screen),
            display.x as i32,
            display.y as i32,
            SRCCOPY | CAPTUREBLT,
        );
        let _ = GdiFlush();
        SelectObject(memory.0, previous);
        result.map_err(|_| "无法采集此显示器，请切回桌面后重试")?;
        let len = width as usize * height as usize * 4;
        let mut rgba = std::slice::from_raw_parts(pixels.cast::<u8>(), len).to_vec();
        for pixel in rgba.chunks_exact_mut(4) {
            pixel.swap(0, 2);
            pixel[3] = 255;
        }
        RgbaImage::from_raw(display.pixel_width, display.pixel_height, rgba)
            .ok_or_else(|| "屏幕截图尺寸无效".into())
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
    let hwnd = HWND(window.hwnd()?.0);
    if overlay {
        // Present and remove the frozen frame without Desktop Window Manager fades.
        set_transitions_disabled(hwnd, true);
    }
    // One native operation keeps position and size in the same physical coordinate space.
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            x.round() as i32,
            y.round() as i32,
            width.round() as i32,
            height.round() as i32,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
        )
    }
    .map_err(|error| tauri::Error::Io(std::io::Error::other(error)))
}

pub fn start_dragging(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    window.start_dragging()
}

pub fn dismiss_launcher(app: &tauri::AppHandle) -> std::time::Duration {
    use tauri::Manager;
    let Some(window) = app.get_webview_window("launcher") else {
        return std::time::Duration::ZERO;
    };
    let hwnd = window.hwnd().ok().map(|hwnd| HWND(hwnd.0));
    let without_animation = hwnd.is_some_and(|hwnd| set_transitions_disabled(hwnd, true));
    crate::windows::dismiss_launcher(app);
    let flushed = unsafe { DwmFlush() }.is_ok();
    if without_animation {
        if let Some(hwnd) = hwnd {
            set_transitions_disabled(hwnd, false);
        }
    }
    if without_animation && flushed {
        std::time::Duration::ZERO
    } else {
        // If DWM does not expose transition control, allow the hide animation to finish.
        std::time::Duration::from_millis(400)
    }
}

fn set_transitions_disabled(hwnd: HWND, disabled: bool) -> bool {
    let value = windows_core::BOOL::from(disabled);
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            std::ptr::from_ref(&value).cast(),
            std::mem::size_of_val(&value) as u32,
        )
    }
    .is_ok()
}
