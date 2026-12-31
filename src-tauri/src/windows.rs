use crate::{
    commands::settings_only,
    floating::{self, Rect, Screen},
    models::{AppResult, LocalPreferences, Position},
    shortcut_tap::ShortcutTap,
    AppContext,
};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Mutex,
};
use tauri::{
    image::Image,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

#[cfg(target_os = "macos")]
extern "C" {
    fn wt_set_application_icon(bytes: *const u8, length: usize);
    fn wt_floating_attach(
        ns_window: *mut std::ffi::c_void,
        png_bytes: *const u8,
        png_length: usize,
        context: *mut std::ffi::c_void,
        on_press: extern "C" fn(*mut std::ffi::c_void),
        on_release: extern "C" fn(*mut std::ffi::c_void),
        on_destroy: extern "C" fn(*mut std::ffi::c_void),
    ) -> bool;
}

const WORKTOOL_MARK_PNG: &[u8] = include_bytes!("../../src/renderer/public/worktool.png");
const TRAY_ICON_SIZE: u32 = 44;

const LAUNCHER_WIDTH: f64 = 808.0;
const LAUNCHER_HEIGHT: f64 = 468.0;

struct DragSession {
    id: u64,
    cursor: PhysicalPosition<f64>,
    anchor: (f64, f64),
    screens: Vec<Screen>,
    moved: bool,
}
#[derive(Default)]
struct WindowState {
    shortcut_recording: AtomicBool,
    drag: Mutex<Option<DragSession>>,
    suppress_click: AtomicBool,
    snap_generation: AtomicU64,
    launcher_loading: AtomicBool,
    screen: Mutex<Option<(i32, i32)>>,
}
pub(crate) fn build(
    app: &AppHandle,
    label: &str,
    query: &str,
    floating: bool,
) -> tauri::Result<WebviewWindow> {
    let launcher = label == "launcher";
    let origin = if cfg!(dev) {
        "http://127.0.0.1:1420"
    } else if cfg!(windows) {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    };
    WebviewWindowBuilder::new(
        app,
        label,
        WebviewUrl::App(format!("index.html?{query}").into()),
    )
    .title("WorkTool")
    .inner_size(
        if floating {
            64.0
        } else if launcher {
            LAUNCHER_WIDTH
        } else {
            1080.0
        },
        if floating {
            64.0
        } else if launcher {
            LAUNCHER_HEIGHT
        } else {
            740.0
        },
    )
    .min_inner_size(
        if floating {
            64.0
        } else if launcher {
            0.0
        } else {
            820.0
        },
        if floating {
            64.0
        } else if launcher {
            0.0
        } else {
            580.0
        },
    )
    .decorations(!floating && !launcher)
    .transparent(floating || launcher)
    .always_on_top(floating || launcher)
    .skip_taskbar(floating || launcher)
    .resizable(!floating && !launcher)
    .maximizable(!floating && !launcher)
    .shadow(!floating && !launcher)
    .focused(!floating && !launcher)
    .visible(false)
    .visible_on_all_workspaces(floating)
    .on_navigation(move |url| {
        let value = url.as_str();
        value.starts_with(&format!("{origin}/"))
            || ((url.scheme() == "wtplugin" && url.host_str() == Some("localhost")
                || url.scheme() == "http" && url.host_str() == Some("wtplugin.localhost"))
                && value.ends_with("/index.html"))
    })
    .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
    .build()
}

pub(crate) fn build_screenshot(app: &AppHandle, label: &str, token: &str, pinned: bool) -> tauri::Result<WebviewWindow> {
    let origin = if cfg!(dev) {
        "http://127.0.0.1:1420/"
    } else if cfg!(windows) {
        "http://tauri.localhost/"
    } else {
        "tauri://localhost/"
    };
    let plugin = if cfg!(windows) { "http://wtplugin.localhost" } else { "wtplugin://localhost" };
    let plugin = format!("{plugin}/{token}/index.html");
    WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html?view=screenshot".into()))
        .title(if pinned { "置顶截图 · WorkTool" } else { "截图 · WorkTool" })
        .decorations(false)
        .transparent(!pinned)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(pinned)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .focused(false)
        .visible(false)
        .visible_on_all_workspaces(pinned)
        .accept_first_mouse(true)
        .on_navigation(move |url| url.as_str().starts_with(origin) || url.as_str() == plugin)
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .build()
}
pub fn show_panel(app: &AppHandle, page: Option<&str>) {
    let handle = app.clone();
    let page = page.map(str::to_owned);
    let _ = app.run_on_main_thread(move || {
        dismiss_launcher(&handle);
        let existing = handle.get_webview_window("main");
        let created = existing.is_none();
        let query = match page.as_deref() {
            Some("settings") => "view=panel&page=settings".into(),
            Some("clipboard-settings") => "view=panel&page=settings&tab=clipboard".into(),
            Some(page)
                if page
                    .strip_prefix("plugin:")
                    .is_some_and(crate::registry::valid_id) =>
            {
                format!("view=panel&plugin={}", &page[7..])
            }
            _ => "view=panel".to_owned(),
        };
        let window = existing.or_else(|| build(&handle, "main", &query, false).ok());
        if let Some(window) = window {
            if created {
                let _ = window.center();
            }
            let _ = ensure_visible(&window);
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
            if !created {
                if let Some(page) = page {
                    let _ = handle.emit_to("main", "app:navigate", page);
                }
            }
        }
    });
}
pub fn show_launcher(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || show_launcher_now(&handle, false));
}
pub fn show_launcher_from_double_tap(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if !is_shortcut_recording(&handle) {
            show_launcher_now(&handle, false);
        }
    });
}
pub fn is_shortcut_recording(app: &AppHandle) -> bool {
    app.state::<WindowState>().shortcut_recording.load(Ordering::Relaxed)
        && app.get_webview_window("main").is_some_and(|main| main.is_focused().unwrap_or(false))
}

fn launcher_bounds(
    origin: PhysicalPosition<i32>,
    available: PhysicalSize<u32>,
    scale: f64,
) -> (PhysicalPosition<i32>, PhysicalSize<u32>) {
    let width = ((LAUNCHER_WIDTH * scale).round() as u32).min(available.width);
    let height = ((LAUNCHER_HEIGHT * scale).round() as u32).min(available.height);
    let position = PhysicalPosition::new(
        origin.x + ((available.width - width) / 2) as i32,
        origin.y + ((available.height - height) / 2) as i32,
    );
    (position, PhysicalSize::new(width, height))
}

fn center_launcher(window: &WebviewWindow) -> tauri::Result<()> {
    let monitor = window
        .cursor_position()
        .and_then(|cursor| window.monitor_from_point(cursor.x, cursor.y))
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return window.center();
    };

    let area = monitor.work_area();
    let (position, size) = launcher_bounds(area.position, area.size, monitor.scale_factor());
    // Move onto the destination display before sizing so its DPI change is applied first.
    window.set_position(position)?;
    window.set_size(size)?;
    window.set_position(position)
}

fn show_launcher_now(app: &AppHandle, from_floating_button: bool) {
    crate::clipboard::remember_launcher(app, from_floating_button);
    let existing = app.get_webview_window("launcher");
    let created = existing.is_none();
    if created {
        app.state::<WindowState>()
            .launcher_loading
            .store(true, Ordering::Relaxed);
    }
    let Some(window) = existing.or_else(|| build(app, "launcher", "view=launcher", false).ok())
    else {
        return;
    };
    if center_launcher(&window).is_err() {
        let _ = window.center();
    }
    // A freshly created popup is shown by launcher_ready after Vue has mounted.
    if app
        .state::<WindowState>()
        .launcher_loading
        .load(Ordering::Relaxed)
    {
        return;
    }
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    let _ = window.emit("launcher:shown", ());
}

#[cfg(test)]
mod launcher_tests {
    use super::*;

    #[test]
    fn round_mark_has_transparent_corners_and_no_white_rim() {
        let icon = round_mark().unwrap();
        let n = icon.width();
        assert_eq!(n, icon.height());
        for (x, y) in [(0, 0), (n - 1, 0), (0, n - 1), (n - 1, n - 1)] {
            assert_eq!(icon.get_pixel(x, y)[3], 0);
        }
        for (x, y) in [(1, n / 2), (n - 2, n / 2), (n / 2, 1), (n / 2, n - 2)] {
            let [red, green, _, alpha] = icon.get_pixel(x, y).0;
            assert_eq!(alpha, 255);
            assert!(green > red);
        }
    }

    #[test]
    fn centers_in_the_work_area_of_a_scaled_secondary_display() {
        let (position, size) = launcher_bounds(
            PhysicalPosition::new(-1600, 40),
            PhysicalSize::new(1600, 860),
            1.25,
        );
        assert_eq!(size, PhysicalSize::new(1010, 585));
        assert_eq!(position, PhysicalPosition::new(-1305, 177));
    }

    #[test]
    fn fits_inside_a_small_work_area() {
        let origin = PhysicalPosition::new(50, -600);
        let available = PhysicalSize::new(800, 600);
        assert_eq!(launcher_bounds(origin, available, 2.0), (origin, available));
    }
}
pub fn launcher_blurred(app: &AppHandle) {
    if !app
        .state::<WindowState>()
        .launcher_loading
        .load(Ordering::Relaxed)
    {
        if let Some(window) = app.get_webview_window("launcher") {
            if !window.is_focused().unwrap_or(false) {
                dismiss_launcher(app);
            }
        }
    }
}
#[tauri::command]
pub async fn launcher_ready(app: AppHandle, window: WebviewWindow) -> AppResult<()> {
    if window.label() != "launcher" {
        return Err("不允许的窗口操作".into());
    }
    window.show().map_err(|_| "无法显示应用列表")?;
    window.set_focus().map_err(|_| "无法激活应用列表")?;
    app.state::<WindowState>()
        .launcher_loading
        .store(false, Ordering::Relaxed);
    let _ = window.emit("window:activity", true);
    Ok(())
}
pub fn dismiss_launcher(app: &AppHandle) {
    let Some(window) = app.get_webview_window("launcher") else {
        return;
    };
    let _ = window.emit("window:activity", false);
    // Keep the rendered launcher and its lists available for the next invocation.
    let _ = window.hide();
}
#[cfg(target_os = "macos")]
extern "C" fn floating_native_press(context: *mut std::ffi::c_void) {
    if context.is_null() {
        return;
    }
    let app = unsafe { &*(context as *const AppHandle) };
    if let Some(window) = app.get_window("floating") {
        let _ = begin_floating_drag(app, &window);
    }
}

#[cfg(target_os = "macos")]
extern "C" fn floating_native_release(context: *mut std::ffi::c_void) {
    if context.is_null() {
        return;
    }
    let app = unsafe { &*(context as *const AppHandle) };
    if let Some(window) = app.get_window("floating") {
        if let Ok(Some(position)) = finish_floating_drag_sync(app, &window) {
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = persist_floating_position(&handle, position).await;
            });
        }
    }
    activate_floating_button(app);
}

#[cfg(target_os = "macos")]
extern "C" fn floating_native_destroy(context: *mut std::ffi::c_void) {
    if !context.is_null() {
        unsafe {
            drop(Box::from_raw(context as *mut AppHandle));
        }
    }
}

#[cfg(target_os = "macos")]
fn build_floating_window(app: &AppHandle) -> tauri::Result<tauri::window::Window> {
    let window = tauri::window::WindowBuilder::new(app, "floating")
        .title("WorkTool")
        .inner_size(64.0, 64.0)
        .min_inner_size(64.0, 64.0)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .maximizable(false)
        .shadow(false)
        .focused(false)
        .visible(false)
        .visible_on_all_workspaces(true)
        .build()?;
    let ns_window = window.ns_window()?;
    let context = Box::into_raw(Box::new(app.clone())) as *mut std::ffi::c_void;
    let attached = unsafe {
        wt_floating_attach(
            ns_window,
            WORKTOOL_MARK_PNG.as_ptr(),
            WORKTOOL_MARK_PNG.len(),
            context,
            floating_native_press,
            floating_native_release,
            floating_native_destroy,
        )
    };
    if !attached {
        let _ = window.destroy();
        return Err(std::io::Error::other("无法初始化原生悬浮按钮").into());
    }
    Ok(window)
}

#[cfg(not(target_os = "macos"))]
fn build_floating_window(app: &AppHandle) -> tauri::Result<tauri::window::Window> {
    build(app, "floating", "view=floating", true)?;
    app.get_window("floating").ok_or(tauri::Error::WindowNotFound)
}

pub fn set_floating(app: &AppHandle, preferences: &LocalPreferences) -> tauri::Result<()> {
    if !preferences.floating {
        if let Some(window) = app.get_window("floating") {
            let state = app.state::<WindowState>();
            state.snap_generation.fetch_add(1, Ordering::Relaxed);
            *state.drag.lock().unwrap() = None;
            window.destroy()?;
        }
        return Ok(());
    }
    if let Some(window) = app.get_window("floating") {
        return window.show();
    }
    let floating = build_floating_window(app)?;
    floating.set_size(LogicalSize::new(64.0, 64.0))?;
    if let Some(position) = &preferences.position {
        floating.set_position(PhysicalPosition::new(position.x, position.y))?;
    } else if let Some(monitor) = floating.primary_monitor()? {
        let area = monitor.work_area();
        let size = floating.outer_size()?;
        floating.set_position(PhysicalPosition::new(
            area.position.x + area.size.width as i32 - size.width as i32,
            area.position.y + (area.size.height as f64 * 0.6) as i32,
        ))?;
    }
    let _ = snap(app);
    floating.show()
}
fn ensure_visible(window: &WebviewWindow) -> tauri::Result<()> {
    let position = window.outer_position()?;
    let size = window.outer_size()?;
    let monitors = window.available_monitors()?;
    let visible = monitors.iter().any(|monitor| {
        let area = monitor.work_area();
        position.x + size.width as i32 > area.position.x + 80
            && position.x < area.position.x + area.size.width as i32 - 80
            && position.y + size.height as i32 > area.position.y + 80
            && position.y < area.position.y + area.size.height as i32 - 80
    });
    if !visible {
        window.center()?;
    }
    Ok(())
}
pub fn register_shortcut(app: &AppHandle, shortcut: &str) -> AppResult<()> {
    let label = shortcut.to_owned();
    app.global_shortcut()
        .on_shortcut(shortcut, move |app, _, event| {
            if event.state == ShortcutState::Pressed {
                // Windows consumes registered key combinations before the WebView sees them.
                // During recording, deliver the existing combination to the input instead.
                if captured_shortcut(app, &label) { return; }
                show_launcher(app);
            }
        })
        .map_err(|_error| {
            #[cfg(debug_assertions)]
            eprintln!("快捷键注册失败: {_error}");
            "快捷键无效或已被其他应用占用，请换一个组合".into()
        })
}
pub fn captured_shortcut(app: &AppHandle, label: &str) -> bool {
    if !is_shortcut_recording(app) {
        return false;
    }
    let Some(main) = app.get_webview_window("main") else {
        return false;
    };
    let _ = main.emit("shortcut:captured", label);
    true
}
pub fn parse_shortcut(value: &str) -> AppResult<Shortcut> {
    value
        .parse()
        .map_err(|_| "快捷键格式不正确，请重新按下组合键".into())
}
pub fn stop_shortcut_recording(app: &AppHandle) {
    app.state::<WindowState>()
        .shortcut_recording
        .store(false, Ordering::Relaxed);
}
#[tauri::command]
pub fn set_shortcut_recording(
    app: AppHandle,
    window: WebviewWindow,
    active: bool,
) -> AppResult<()> {
    settings_only(&window)?;
    let active = active && window.is_focused().map_err(|_| "无法读取窗口焦点")?;
    app.state::<WindowState>()
        .shortcut_recording
        .store(active, Ordering::Relaxed);
    Ok(())
}
fn round_mark() -> image::ImageResult<image::RgbaImage> {
    Ok(image::load_from_memory_with_format(WORKTOOL_MARK_PNG, image::ImageFormat::Png)?.into_rgba8())
}

pub fn setup(
    app: &tauri::App,
    preferences: &LocalPreferences,
) -> Result<(), Box<dyn std::error::Error>> {
    let mark = round_mark()?;
    #[cfg(target_os = "macos")]
    unsafe {
        wt_set_application_icon(WORKTOOL_MARK_PNG.as_ptr(), WORKTOOL_MARK_PNG.len());
    }
    app.manage(WindowState::default());
    app.manage(ShortcutTap::default());
    let tap = app.state::<ShortcutTap>();
    let tap_error = tap.prepare(app.handle(), preferences.double_tap_key, false).err();
    if tap_error.is_none() {
        tap.set_launcher(preferences.double_tap_key);
    }
    set_floating(app.handle(), preferences)?;
    show_launcher(app.handle());
    let open = MenuItem::with_id(app, "open", "打开启动器", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "管理中心", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出桌面工具", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &settings, &quit])?;
    let tray_mark = image::imageops::resize(
        &mark,
        TRAY_ICON_SIZE,
        TRAY_ICON_SIZE,
        image::imageops::FilterType::Triangle,
    );
    drop(mark);
    let icon = Image::new(tray_mark.as_raw(), tray_mark.width(), tray_mark.height());
    TrayIconBuilder::new()
        .icon(icon)
        .tooltip("桌面工具")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_launcher(app),
            "settings" => show_panel(app, Some("settings")),
            "quit" => {
                app.state::<AppContext>()
                    .quitting
                    .store(true, Ordering::Relaxed);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                show_launcher(tray.app_handle());
            }
        })
        .build(app)?;
    // 即使快捷键注册失败，应用和设置页仍应可用。
    let shortcut_error = register_shortcut(app.handle(), &preferences.shortcut).err();
    if let Some(error) = shortcut_error.or(tap_error) {
        let handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            let _ = handle.emit("app:notice", error);
        });
    }
    Ok(())
}
#[tauri::command]
pub async fn open_management(
    app: AppHandle,
    window: WebviewWindow,
    page: Option<String>,
) -> AppResult<()> {
    if !matches!(window.label(), "main" | "launcher") {
        return Err("当前窗口无法打开管理中心".into());
    }
    show_panel(&app, page.as_deref());
    Ok(())
}
#[tauri::command]
pub async fn hide_window(app: AppHandle, window: WebviewWindow) -> AppResult<()> {
    if window.label() == "launcher" {
        dismiss_launcher(&app);
        return Ok(());
    }
    window.close().map_err(|_| "无法关闭当前窗口".into())
}
#[tauri::command]
pub fn window_activity(window: WebviewWindow) -> bool {
    window.is_visible().unwrap_or(false)
        && !window.is_minimized().unwrap_or(true)
        && window.is_focused().unwrap_or(false)
}
fn activate_floating_button(app: &AppHandle) {
    if app
        .state::<WindowState>()
        .suppress_click
        .swap(false, Ordering::Relaxed)
    {
        return;
    }
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || show_launcher_now(&handle, true));
}

#[tauri::command]
pub async fn toggle_panel(app: AppHandle, window: WebviewWindow) -> AppResult<()> {
    if window.label() != "floating" {
        return Err("不允许的窗口操作".into());
    }
    activate_floating_button(&app);
    Ok(())
}
#[tauri::command]
pub async fn launch_application(
    app: AppHandle,
    window: WebviewWindow,
    id: String,
    feature: Option<String>,
    text: Option<String>,
    detached: Option<bool>,
) -> AppResult<()> {
    if !matches!(window.label(), "main" | "launcher") {
        return Err("请从启动器或管理中心打开插件".into());
    }
    if id == crate::screenshot::ID {
        if text.is_some() || feature.as_deref().is_some_and(|feature| feature != crate::screenshot::FEATURE) {
            return Err("截图入口参数无效".into());
        }
        let from_launcher = window.label() == "launcher";
        let result = crate::screenshot::launch(&app, from_launcher).await;
        if from_launcher && result.is_err() {
            show_launcher(&app);
        }
        return result;
    }
    let target = (id == crate::clipboard::ID && window.label() == "launcher")
        .then(|| crate::clipboard::launcher_target(&app))
        .flatten();
    crate::runtime::launch(&app, id, feature, text, detached.unwrap_or(false), target).await?;
    dismiss_launcher(&app);
    Ok(())
}
fn screens(window: &tauri::window::Window) -> tauri::Result<Vec<Screen>> {
    Ok(window
        .available_monitors()?
        .iter()
        .map(|m| {
            let area = m.work_area();
            Screen {
                bounds: Rect {
                    x: m.position().x,
                    y: m.position().y,
                    width: m.size().width,
                    height: m.size().height,
                },
                work: Rect {
                    x: area.position.x,
                    y: area.position.y,
                    width: area.size.width,
                    height: area.size.height,
                },
                scale: m.scale_factor(),
            }
        })
        .collect())
}

// The caller holds the drag lock, so an old tick cannot undo the final snap.
fn move_drag(
    window: &tauri::window::Window,
    state: &WindowState,
    session: &mut DragSession,
) -> tauri::Result<()> {
    let cursor = window.cursor_position()?;
    if (cursor.x - session.cursor.x).hypot(cursor.y - session.cursor.y) > 5.0 {
        session.moved = true;
    }
    if session.moved {
        if let Some(index) = floating::cursor_screen(&session.screens, cursor.x, cursor.y) {
            let screen = session.screens[index];
            *state.screen.lock().unwrap() = Some(screen.key());
            let (x, y) = floating::drag_position(screen, (cursor.x, cursor.y), session.anchor);
            window.set_position(PhysicalPosition::new(x, y))?;
        }
    }
    Ok(())
}

fn begin_floating_drag(app: &AppHandle, window: &tauri::window::Window) -> AppResult<()> {
    let cursor = window.cursor_position().map_err(|_| "无法读取鼠标位置")?;
    let origin = window.outer_position().map_err(|_| "无法读取窗口位置")?;
    let size = window.outer_size().map_err(|_| "无法读取窗口大小")?;
    let screens = screens(window).map_err(|_| "无法读取显示器信息")?;
    let state = app.state::<WindowState>();
    let id = {
        let mut drag = state.drag.lock().unwrap();
        if drag.is_some() {
            return Ok(());
        }
        let id = state.snap_generation.fetch_add(1, Ordering::Relaxed) + 1;
        *drag = Some(DragSession {
            id,
            cursor,
            screens,
            anchor: (
                ((cursor.x - origin.x as f64) / size.width.max(1) as f64).clamp(0.0, 1.0),
                ((cursor.y - origin.y as f64) / size.height.max(1) as f64).clamp(0.0, 1.0),
            ),
            moved: false,
        });
        id
    };
    state.suppress_click.store(false, Ordering::Relaxed);
    let app = app.clone();
    let window = window.clone();
    std::thread::spawn(move || {
        let started = std::time::Instant::now();
        loop {
            std::thread::sleep(std::time::Duration::from_millis(16));
            let state = app.state::<WindowState>();
            let mut drag = state.drag.lock().unwrap();
            let Some(session) = drag.as_mut().filter(|s| s.id == id) else {
                break;
            };
            if started.elapsed().as_secs() > 30 || move_drag(&window, &state, session).is_err() {
                state.suppress_click.store(session.moved, Ordering::Relaxed);
                *drag = None;
                drop(drag);
                queue_snap(&app);
                break;
            }
        }
    });
    Ok(())
}

fn finish_floating_drag_sync(
    app: &AppHandle,
    window: &tauri::window::Window,
) -> AppResult<Option<Position>> {
    let state = app.state::<WindowState>();
    let mut drag = state.drag.lock().unwrap();
    let Some(mut session) = drag.take() else {
        return Ok(None);
    };
    // Sample release too, including a drag shorter than one polling interval.
    if let Ok(current) = screens(window) {
        session.screens = current;
    }
    let _ = move_drag(window, &state, &mut session);
    state.suppress_click.store(session.moved, Ordering::Relaxed);
    snap_locked(app, &state)
        .map(Some)
        .map_err(|_| "无法调整悬浮按钮位置".into())
}

async fn persist_floating_position(app: &AppHandle, position: Position) -> AppResult<()> {
    let context = app.state::<AppContext>();
    let mut local = context.local.lock().await;
    let mut preferences = local.preferences();
    preferences.position = Some(position);
    local.set_preferences(preferences)
}

#[tauri::command]
pub async fn drag_start(app: AppHandle, window: WebviewWindow) -> AppResult<()> {
    if window.label() != "floating" {
        return Err("不允许的窗口操作".into());
    }
    let floating = app.get_window("floating").ok_or("找不到悬浮按钮窗口")?;
    begin_floating_drag(&app, &floating)
}
#[tauri::command]
pub async fn drag_end(app: AppHandle, window: WebviewWindow) -> AppResult<()> {
    if window.label() != "floating" {
        return Err("不允许的窗口操作".into());
    }
    let floating = app.get_window("floating").ok_or("找不到悬浮按钮窗口")?;
    let Some(position) = finish_floating_drag_sync(&app, &floating)? else {
        return Ok(());
    };
    persist_floating_position(&app, position).await
}
fn snap(app: &AppHandle) -> tauri::Result<Position> {
    let state = app.state::<WindowState>();
    let drag = state.drag.lock().unwrap();
    if drag.is_some() {
        let position = app
            .get_window("floating")
            .ok_or(tauri::Error::WindowNotFound)?
            .outer_position()?;
        return Ok(Position {
            x: position.x,
            y: position.y,
        });
    }
    snap_locked(app, &state)
}
fn snap_locked(app: &AppHandle, state: &WindowState) -> tauri::Result<Position> {
    let window = app
        .get_window("floating")
        .ok_or(tauri::Error::WindowNotFound)?;
    let position = window.outer_position()?;
    let size = window.outer_size()?;
    let screens = screens(&window)?;
    let preferred = *state.screen.lock().unwrap();
    let Some(index) = floating::window_screen(
        &screens,
        Rect {
            x: position.x,
            y: position.y,
            width: size.width,
            height: size.height,
        },
        preferred,
    ) else {
        return Ok(Position {
            x: position.x,
            y: position.y,
        });
    };
    let screen = screens[index];
    *state.screen.lock().unwrap() = Some(screen.key());
    let (x, y) = floating::snap_position(screen, position.x, position.y);
    if position.x != x || position.y != y {
        window.set_position(PhysicalPosition::new(x, y))?;
    }
    Ok(Position { x, y })
}
pub fn queue_snap(app: &AppHandle) {
    let state = app.state::<WindowState>();
    // set_position can dispatch window events while its caller holds the lock.
    // The UI thread must never wait for that caller.
    let Ok(drag) = state.drag.try_lock() else {
        return;
    };
    if drag.is_some() {
        return;
    }
    drop(drag);
    let generation = state.snap_generation.fetch_add(1, Ordering::Relaxed) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let position = {
            let state = app.state::<WindowState>();
            let drag = state.drag.lock().unwrap();
            if state.snap_generation.load(Ordering::Relaxed) != generation || drag.is_some() {
                return;
            }
            snap_locked(&app, &state)
        };
        if let Ok(position) = position {
            let context = app.state::<AppContext>();
            let mut local = context.local.lock().await;
            let old = local.preferences();
            if old
                .position
                .as_ref()
                .is_none_or(|p| p.x != position.x || p.y != position.y)
            {
                let mut next = old;
                next.position = Some(position);
                let _ = local.set_preferences(next);
            }
        }
    });
}
