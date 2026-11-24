use super::{AppResult, InstalledApp, ICON_SIZE};
use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};
use std::ffi::c_void;
use windows::{
    core::{HSTRING, PWSTR},
    Win32::{
        Foundation::{RPC_E_CHANGED_MODE, SIZE},
        Graphics::{
            Gdi::{DeleteObject, HBITMAP},
            Imaging::{
                CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory,
                IWICPalette, WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom,
                WICBitmapUsePremultipliedAlpha,
            },
        },
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx,
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
        },
        UI::{
            Shell::{
                BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem,
                IShellItemImageFactory, SHCreateItemFromParsingName, SHGetIDListFromObject,
                SHGetKnownFolderItem, ShellExecuteExW, KF_FLAG_DEFAULT, SEE_MASK_FLAG_NO_UI,
                SEE_MASK_INVOKEIDLIST, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SIGDN,
                SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY, SIIGBF_ICONONLY,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
};

struct Apartment(bool);

impl Apartment {
    fn enter() -> windows::core::Result<Self> {
        let result = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if result == RPC_E_CHANGED_MODE {
            return Ok(Self(false));
        }
        result.ok()?;
        Ok(Self(true))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

struct ShellMemory(*mut c_void);

impl Drop for ShellMemory {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0)) };
    }
}

struct ShellBitmap(HBITMAP);

impl Drop for ShellBitmap {
    fn drop(&mut self) {
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

fn display_name(item: &IShellItem, kind: SIGDN) -> windows::core::Result<String> {
    let value = unsafe { item.GetDisplayName(kind)? };
    let _memory = ShellMemory(value.0.cast());
    if value == PWSTR::null() {
        return Ok(String::new());
    }
    Ok(unsafe { value.to_string() }.unwrap_or_default())
}

pub(super) fn scan() -> AppResult<Vec<InstalledApp>> {
    enumerate().map_err(|_| "无法读取 Windows 应用目录".into())
}

fn enumerate() -> windows::core::Result<Vec<InstalledApp>> {
    let _apartment = Apartment::enter()?;
    let folder: IShellItem =
        unsafe { SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)? };
    let entries: IEnumShellItems =
        unsafe { folder.BindToHandler(None::<&IBindCtx>, &BHID_EnumItems)? };
    let mut apps = Vec::new();
    loop {
        let mut next = [None];
        unsafe { entries.Next(&mut next, None)? };
        let [Some(item)] = next else { break };
        let (Ok(name), Ok(location)) = (
            display_name(&item, SIGDN_NORMALDISPLAY),
            display_name(&item, SIGDN_DESKTOPABSOLUTEPARSING),
        ) else {
            continue;
        };
        if !name.trim().is_empty() && !location.is_empty() {
            apps.push(InstalledApp::new(location, name, Vec::new()));
        }
    }
    Ok(apps)
}

pub(super) fn icon(location: &str) -> Option<Vec<u8>> {
    let _apartment = Apartment::enter().ok()?;
    let size = ICON_SIZE as i32;
    let (width, height, pixels) = unsafe {
        let item: IShellItemImageFactory =
            SHCreateItemFromParsingName(&HSTRING::from(location), None::<&IBindCtx>).ok()?;
        let bitmap = ShellBitmap(
            item.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY)
                .ok()?,
        );
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let source = wic
            .CreateBitmapFromHBITMAP(bitmap.0, Default::default(), WICBitmapUsePremultipliedAlpha)
            .ok()?;
        let rgba = wic.CreateFormatConverter().ok()?;
        rgba.Initialize(
            &source,
            &GUID_WICPixelFormat32bppRGBA,
            WICBitmapDitherTypeNone,
            None::<&IWICPalette>,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .ok()?;
        let (mut width, mut height) = (0, 0);
        rgba.GetSize(&mut width, &mut height).ok()?;
        if !(1..=ICON_SIZE).contains(&width) || !(1..=ICON_SIZE).contains(&height) {
            return None;
        }
        let stride = width * 4;
        let mut pixels = vec![0; (stride * height) as usize];
        rgba.CopyPixels(std::ptr::null(), stride, &mut pixels)
            .ok()?;
        (width, height, pixels)
    };
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(&pixels, width, height, ExtendedColorType::Rgba8)
        .ok()?;
    Some(png)
}

pub(super) fn open(location: &str) -> AppResult<()> {
    execute(location).map_err(|_| "Windows 无法打开此应用".into())
}

fn execute(location: &str) -> windows::core::Result<()> {
    let _apartment = Apartment::enter()?;
    let path = HSTRING::from(location);
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&path, None::<&IBindCtx>)?;
        let pidl = ShellMemory(SHGetIDListFromObject(&item)?.cast());
        ShellExecuteExW(&mut SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpIDList: pidl.0,
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        })
    }
}
