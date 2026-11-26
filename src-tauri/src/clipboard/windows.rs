use super::DragData;
use crate::models::AppResult;
use std::{
    mem::{size_of, ManuallyDrop},
    os::windows::ffi::OsStrExt,
    ptr,
};
use tauri::WebviewWindow;
use windows::{
    core::{implement, w, Ref, Result, BOOL, HRESULT},
    Win32::{
        Foundation::{DV_E_FORMATETC, E_NOTIMPL, HWND, S_OK},
        System::{
            Com::{
                IAdviseSink, IDataObject, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA,
                DATADIR_GET, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
            },
            DataExchange::{GetClipboardSequenceNumber, RegisterClipboardFormatW},
            Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
            Ole::{IDropSource, OleInitialize, OleUninitialize, DROPEFFECT_COPY},
        },
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
                KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LBUTTON, VK_LWIN,
                VK_MENU, VK_RETURN, VK_RWIN, VK_SHIFT, VK_V,
            },
            Shell::{SHCreateStdEnumFmtEtc, SHDoDragDrop},
            WindowsAndMessaging::{
                GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindow,
                SetForegroundWindow,
            },
        },
    },
};

#[derive(Clone)]
pub struct Target {
    handle: usize,
    pid: u32,
    thread: u32,
}

pub fn sequence() -> i64 {
    unsafe { GetClipboardSequenceNumber() as i64 }
}

fn identity(window: HWND) -> (u32, u32) {
    let mut pid = 0;
    let thread = unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    (pid, thread)
}

pub fn capture_target() -> Option<Target> {
    let window = unsafe { GetForegroundWindow() };
    let (pid, thread) = identity(window);
    (thread != 0 && pid != std::process::id()).then_some(Target {
        handle: window.0 as usize,
        pid,
        thread,
    })
}

impl Target {
    fn window(&self) -> HWND {
        HWND(self.handle as *mut _)
    }
    fn valid(&self) -> bool {
        let window = self.window();
        (unsafe { IsWindow(Some(window)).as_bool() && !IsIconic(window).as_bool() })
            && identity(window) == (self.pid, self.thread)
    }
}

pub fn restore_native(target: &Target) -> bool {
    if !target.valid() {
        return false;
    }
    unsafe {
        if GetForegroundWindow() != target.window() {
            let _ = SetForegroundWindow(target.window());
        }
    }
    true
}

fn key_down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(key.0 as i32) < 0 }
}

pub fn paste_native(target: &Target) -> bool {
    if !target.valid()
        || unsafe { GetForegroundWindow() } != target.window()
        || [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, VK_RETURN]
            .into_iter()
            .any(key_down)
    {
        return false;
    }
    let key = |w_vk, dw_flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: w_vk,
                dwFlags: dw_flags,
                ..Default::default()
            },
        },
    };
    let inputs = [
        key(VK_CONTROL, KEYBD_EVENT_FLAGS(0)),
        key(VK_V, KEYBD_EVENT_FLAGS(0)),
        key(VK_V, KEYEVENTF_KEYUP),
        key(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) as usize == inputs.len() }
}

#[implement(IDataObject)]
struct DragObject {
    format: u16,
    bytes: Vec<u8>,
}

impl DragObject {
    fn descriptor(&self) -> FORMATETC {
        FORMATETC {
            cfFormat: self.format,
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
            ..Default::default()
        }
    }
}

impl IDataObject_Impl for DragObject_Impl {
    fn GetData(&self, format: *const FORMATETC) -> Result<STGMEDIUM> {
        self.QueryGetData(format).ok()?;
        unsafe {
            let global = GlobalAlloc(GMEM_MOVEABLE, self.bytes.len())?;
            let data = GlobalLock(global);
            if data.is_null() {
                let _ = windows::Win32::Foundation::GlobalFree(Some(global));
                return Err(windows::core::Error::from_thread());
            }
            ptr::copy_nonoverlapping(self.bytes.as_ptr(), data.cast(), self.bytes.len());
            let _ = GlobalUnlock(global);
            Ok(STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 { hGlobal: global },
                pUnkForRelease: ManuallyDrop::new(None),
            })
        }
    }

    fn QueryGetData(&self, format: *const FORMATETC) -> HRESULT {
        let Some(format) = (unsafe { format.as_ref() }) else {
            return DV_E_FORMATETC;
        };
        let supported = self.descriptor();
        if format.cfFormat == supported.cfFormat
            && format.dwAspect == supported.dwAspect
            && format.lindex == -1
            && format.tymed & supported.tymed != 0
        {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }

    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, output: *mut FORMATETC) -> HRESULT {
        if let Some(output) = unsafe { output.as_mut() } {
            output.ptd = ptr::null_mut();
        }
        E_NOTIMPL
    }
    fn EnumFormatEtc(&self, direction: u32) -> Result<IEnumFORMATETC> {
        if direction == DATADIR_GET.0 as u32 {
            unsafe { SHCreateStdEnumFmtEtc(&[self.descriptor()]) }
        } else {
            Err(E_NOTIMPL.into())
        }
    }
    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> {
        Err(E_NOTIMPL.into())
    }
    fn DUnadvise(&self, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
        Err(E_NOTIMPL.into())
    }
}

pub fn drag_native(window: &WebviewWindow, data: DragData) -> AppResult<()> {
    if !key_down(VK_LBUTTON) {
        return Err("请按住鼠标左键拖出条目".into());
    }
    let owner = window.hwnd().map_err(|_| "找不到拖拽窗口")?;
    let (format, bytes) = match data {
        DragData::Files(paths) => {
            // DROPFILES header followed by a double-NUL-terminated UTF-16 path list.
            let mut bytes = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0];
            for path in paths {
                bytes.extend(
                    path.as_os_str()
                        .encode_wide()
                        .chain([0])
                        .flat_map(u16::to_le_bytes),
                );
            }
            bytes.extend([0, 0]);
            (15, bytes) // CF_HDROP
        }
        DragData::Image(png) => (unsafe { RegisterClipboardFormatW(w!("PNG")) } as u16, png),
    };
    if format == 0 {
        return Err("无法注册原生拖拽格式".into());
    }
    unsafe {
        OleInitialize(None).map_err(|_| "无法初始化原生拖拽")?;
        let object: IDataObject = DragObject { format, bytes }.into();
        let result = SHDoDragDrop(Some(owner), &object, None::<&IDropSource>, DROPEFFECT_COPY);
        drop(object);
        OleUninitialize();
        result.map(|_| ()).map_err(|_| "原生拖拽失败".into())
    }
}
