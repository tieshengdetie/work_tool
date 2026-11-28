use crate::models::AppResult;
use image::{ImageEncoder, RgbaImage};
use serde::Serialize;

pub const MAX_PIXELS: u64 = 48 * 1024 * 1024;
pub const MAX_PNG: usize = 200 * 1024 * 1024;
const MAX_DESKTOP_PIXELS: u64 = 96 * 1024 * 1024;

#[cfg(windows)]
#[path = "windows.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Display {
    pub id: u32,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub scale: f64,
    pub pixel_width: u32,
    pub pixel_height: u32,
}

pub struct Frame {
    pub display: Display,
    pub png: Vec<u8>,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct WindowRegion {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct PixelRegion {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl Display {
    pub fn window_region(self, bounds: WindowRegion) -> Option<PixelRegion> {
        let left = bounds.x.max(self.x);
        let top = bounds.y.max(self.y);
        let right = (bounds.x + bounds.width).min(self.x + self.width);
        let bottom = (bounds.y + bounds.height).min(self.y + self.height);
        if left >= right || top >= bottom {
            return None;
        }
        let scale_x = f64::from(self.pixel_width) / self.width;
        let scale_y = f64::from(self.pixel_height) / self.height;
        let x = ((left - self.x) * scale_x).round() as u32;
        let y = ((top - self.y) * scale_y).round() as u32;
        let right = ((right - self.x) * scale_x).round() as u32;
        let bottom = ((bottom - self.y) * scale_y).round() as u32;
        (right > x && bottom > y).then(|| PixelRegion {
            x,
            y,
            width: right - x,
            height: bottom - y,
        })
    }

    pub fn cursor_pixel(self, cursor: tauri::PhysicalPosition<f64>) -> Option<[f64; 2]> {
        let (x, y) = (cursor.x - self.x, cursor.y - self.y);
        (x >= 0.0 && x < self.width && y >= 0.0 && y < self.height).then(|| {
            [
                x * f64::from(self.pixel_width) / self.width,
                y * f64::from(self.pixel_height) / self.height,
            ]
        })
    }
}

#[cfg(any(windows, target_os = "macos"))]
pub use platform::window_regions;

#[cfg(not(any(windows, target_os = "macos")))]
pub fn window_regions() -> Vec<WindowRegion> {
    Vec::new()
}

pub fn topology(app: &tauri::AppHandle) -> AppResult<Vec<Display>> {
    #[cfg(any(windows, target_os = "macos"))]
    {
        let mut displays = platform::displays(app)?;
        displays.sort_by_key(|display| display.id);
        Ok(displays)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = app;
        Err("截图支持 Windows 和 macOS".into())
    }
}

pub fn capture(displays: &[Display]) -> AppResult<Vec<Frame>> {
    if displays.is_empty() {
        return Err("未检测到可截图的显示器".into());
    }
    let mut total = 0;
    for display in displays {
        let pixels = u64::from(display.pixel_width) * u64::from(display.pixel_height);
        if pixels == 0 || pixels > MAX_PIXELS || total + pixels > MAX_DESKTOP_PIXELS {
            return Err("显示器总分辨率超过截图上限".into());
        }
        total += pixels;
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        platform::capture(displays)?
            .into_iter()
            .zip(displays)
            .map(|(image, &display)| {
                if image.dimensions() != (display.pixel_width, display.pixel_height) {
                    return Err("显示器分辨率已变化，请重试截图".into());
                }
                Ok(Frame {
                    display,
                    png: encode(&image)?,
                })
            })
            .collect()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    Err("截图支持 Windows 和 macOS".into())
}

pub fn encode(image: &RgbaImage) -> AppResult<Vec<u8>> {
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new_with_quality(
        &mut png,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Adaptive,
    )
    .write_image(
        image.as_raw(),
        image.width(),
        image.height(),
        image::ExtendedColorType::Rgba8,
    )
    .map_err(|_| "无法生成 PNG 图像")?;
    if png.len() > MAX_PNG {
        return Err("PNG 图像超过截图大小上限".into());
    }
    Ok(png)
}

#[cfg(target_os = "macos")]
pub use platform::cursor;
#[cfg(windows)]
pub use platform::dismiss_launcher;
pub use platform_window::{place, start_dragging};
#[cfg(not(windows))]
pub fn dismiss_launcher(app: &tauri::AppHandle) -> std::time::Duration {
    crate::windows::dismiss_launcher(app);
    std::time::Duration::from_millis(100)
}
#[cfg(not(target_os = "macos"))]
pub fn cursor(app: &tauri::AppHandle) -> Option<tauri::PhysicalPosition<f64>> {
    app.cursor_position().ok()
}
#[cfg(windows)]
use platform as platform_window;
#[cfg(target_os = "macos")]
use platform as platform_window;
#[cfg(not(any(windows, target_os = "macos")))]
mod platform_window {
    pub fn place(
        _: &tauri::WebviewWindow,
        _: f64,
        _: f64,
        _: f64,
        _: f64,
        _: bool,
    ) -> tauri::Result<()> {
        Ok(())
    }
    pub fn start_dragging(window: &tauri::WebviewWindow) -> tauri::Result<()> {
        window.start_dragging()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_window_to_negative_origin_display_and_converts_to_frame_pixels() {
        let display = Display {
            id: 1,
            x: -1600.0,
            y: -40.0,
            width: 1600.0,
            height: 900.0,
            scale: 1.25,
            pixel_width: 2000,
            pixel_height: 1125,
        };
        assert_eq!(
            display.window_region(WindowRegion {
                x: -120.0,
                y: -80.0,
                width: 320.0,
                height: 180.0
            }),
            Some(PixelRegion {
                x: 1850,
                y: 0,
                width: 150,
                height: 175
            }),
        );
        assert!(display
            .window_region(WindowRegion {
                x: 0.0,
                y: 0.0,
                width: 500.0,
                height: 500.0
            })
            .is_none());
        assert_eq!(
            display.cursor_pixel(tauri::PhysicalPosition::new(-120.0, 0.0)),
            Some([1850.0, 50.0])
        );
        assert_eq!(
            display.cursor_pixel(tauri::PhysicalPosition::new(0.0, 0.0)),
            None
        );
    }
}
