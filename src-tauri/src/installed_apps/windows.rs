use super::{AppResult, InstalledApp, ICON_SIZE};
use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};
use std::{ffi::c_void, fs, path::Path};
use windows::{
    core::{Interface, HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::{RPC_E_CHANGED_MODE, SIZE},
        Graphics::{
            Gdi::{DeleteObject, HBITMAP},
            Imaging::{
                CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICBitmapSource,
                IWICImagingFactory, IWICPalette, WICBitmapDitherTypeNone,
                WICBitmapPaletteTypeCustom, WICBitmapUsePremultipliedAlpha,
            },
        },
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx,
                IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
            },
            Environment::ExpandEnvironmentStringsW,
        },
        UI::{
            Shell::{
                BHID_EnumItems, ExtractIconExW, FOLDERID_AppsFolder, FOLDERID_CommonPrograms,
                FOLDERID_Programs, IEnumShellItems, IShellItem, IShellItemImageFactory,
                IShellLinkW, SHCreateItemFromParsingName, SHGetFileInfoW, SHGetIDListFromObject,
                SHGetKnownFolderItem, SHGetKnownFolderPath, ShellExecuteExW, ShellLink,
                KF_FLAG_DEFAULT, SEE_MASK_FLAG_NO_UI, SEE_MASK_INVOKEIDLIST, SEE_MASK_NOASYNC,
                SHELLEXECUTEINFOW, SHFILEINFOW, SHGFI_ICON, SHGFI_PIDL, SIGDN,
                SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
                SIIGBF_ICONONLY, SLGP_RAWPATH,
            },
            WindowsAndMessaging::{DestroyIcon, HICON, SW_SHOWNORMAL},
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

struct ShellIcon(HICON);

impl Drop for ShellIcon {
    fn drop(&mut self) {
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

fn shell_string(value: PWSTR) -> String {
    let _memory = ShellMemory(value.0.cast());
    if value == PWSTR::null() {
        return String::new();
    }
    unsafe { value.to_string() }.unwrap_or_default()
}

fn display_name(item: &IShellItem, kind: SIGDN) -> windows::core::Result<String> {
    unsafe { item.GetDisplayName(kind) }.map(shell_string)
}

pub(super) fn scan() -> AppResult<Vec<InstalledApp>> {
    let _apartment = Apartment::enter().map_err(|_| "无法读取 Windows 应用目录")?;
    let mut apps = Vec::new();
    for folder in [FOLDERID_Programs, FOLDERID_CommonPrograms] {
        if let Ok(path) = unsafe { SHGetKnownFolderPath(&folder, KF_FLAG_DEFAULT, None) } {
            let path = shell_string(path);
            if !path.is_empty() {
                collect_programs(Path::new(&path), &mut apps);
            }
        }
    }
    apps.extend(packaged_apps().unwrap_or_default());
    Ok(apps)
}

fn packaged_apps() -> windows::core::Result<Vec<InstalledApp>> {
    let folder: IShellItem =
        unsafe { SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)? };
    let entries: IEnumShellItems =
        unsafe { folder.BindToHandler(None::<&IBindCtx>, &BHID_EnumItems)? };
    let mut apps = Vec::new();
    loop {
        let mut next = [None];
        unsafe { entries.Next(&mut next, None)? };
        let [Some(item)] = next else { break };
        let (Ok(name), Ok(location), Ok(app_id)) = (
            display_name(&item, SIGDN_NORMALDISPLAY),
            display_name(&item, SIGDN_DESKTOPABSOLUTEPARSING),
            display_name(&item, SIGDN_PARENTRELATIVEPARSING),
        ) else {
            continue;
        };
        if !name.trim().is_empty()
            && !location.is_empty()
            && (is_packaged_app(&app_id) || is_packaged_app(&location))
        {
            apps.push(InstalledApp::new(location, name, Vec::new()));
        }
    }
    Ok(apps)
}

fn is_packaged_app(parsing_name: &str) -> bool {
    let id = parsing_name.rsplit('\\').next().unwrap_or_default();
    let Some((family, application)) = id.split_once('!') else {
        return false;
    };
    let Some((package, publisher)) = family.rsplit_once('_') else {
        return false;
    };
    !package.is_empty()
        && !application.is_empty()
        && publisher.len() == 13
        && publisher.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn collect_programs(directory: &Path, apps: &mut Vec<InstalledApp>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            collect_programs(&path, apps);
        } else if file_type.is_file() {
            apps.extend(program_entry(&path));
        }
    }
}

fn program_entry(path: &Path) -> Option<InstalledApp> {
    let location = path.to_str()?;
    let stem = path.file_stem()?.to_str()?;
    if is_shortcut(path) {
        let shortcut = read_shortcut(location).ok()?;
        let target = shortcut_target(&shortcut)?;
        let mut args = [0; 32_768];
        unsafe { shortcut.GetArguments(&mut args) }.ok()?;
        let target = Path::new(&target);
        if !is_application_target(target, &wide_string(&args)) || !target.is_file() {
            return None;
        }
    } else if !is_application_target(path, "") {
        return None;
    }
    let name = unsafe { SHCreateItemFromParsingName(&HSTRING::from(location), None::<&IBindCtx>) }
        .and_then(|item| display_name(&item, SIGDN_NORMALDISPLAY))
        .ok()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| stem.to_owned());
    Some(InstalledApp::new(
        location.to_owned(),
        name,
        vec![stem.to_owned()],
    ))
}

fn is_shortcut(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
}

fn is_application_target(target: &Path, arguments: &str) -> bool {
    let Some(name) = target.file_stem().and_then(|name| name.to_str()) else {
        return false;
    };
    let name = name.to_ascii_lowercase();
    let uninstall = name.strip_prefix("unins").is_some_and(|suffix| {
        !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
    });
    target
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        && !matches!(
            name.as_str(),
            "msiexec" | "uninstall" | "uninstaller" | "uninst" | "hh" | "winhlp32"
        )
        && !(name == "explorer" && !arguments.trim().is_empty())
        && !uninstall
        && !arguments.split_whitespace().any(|arg| {
            arg.eq_ignore_ascii_case("--uninstall")
                || arg.eq_ignore_ascii_case("--squirrel-uninstall")
        })
}

fn read_shortcut(location: &str) -> windows::core::Result<IShellLinkW> {
    unsafe {
        let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shortcut
            .cast::<IPersistFile>()?
            .Load(&HSTRING::from(location), STGM_READ)?;
        Ok(shortcut)
    }
}

fn wide_string(buffer: &[u16]) -> String {
    let end = buffer
        .iter()
        .position(|char| *char == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

fn expand_path(path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let source = HSTRING::from(path);
    let length = unsafe { ExpandEnvironmentStringsW(&source, None) };
    if length == 0 {
        return None;
    }
    let mut expanded = vec![0; length as usize];
    let written = unsafe { ExpandEnvironmentStringsW(&source, Some(&mut expanded)) };
    (written > 0 && written <= length).then(|| wide_string(&expanded))
}

fn shortcut_target(shortcut: &IShellLinkW) -> Option<String> {
    let mut path = [0; 32_768];
    for flags in [0, SLGP_RAWPATH.0 as u32] {
        if unsafe { shortcut.GetPath(&mut path, std::ptr::null_mut(), flags) }.is_ok() {
            if let Some(target) = expand_path(&wide_string(&path)) {
                return Some(target);
            }
        }
        path[0] = 0;
    }
    None
}

fn resource_icon(path: &str, index: i32) -> Option<ShellIcon> {
    let mut icon = HICON::default();
    let count = unsafe { ExtractIconExW(&HSTRING::from(path), index, Some(&mut icon), None, 1) };
    (count == 1 && !icon.is_invalid()).then(|| ShellIcon(icon))
}

fn shortcut_icon(location: &str, wic: &IWICImagingFactory) -> Option<Vec<u8>> {
    let shortcut = read_shortcut(location).ok()?;
    let mut path = [0; 32_768];
    let mut index = 0;
    if unsafe { shortcut.GetIconLocation(&mut path, &mut index) }.is_ok() {
        if let Some(png) = expand_path(&wide_string(&path))
            .and_then(|path| encode_icon(wic, resource_icon(&path, index)?))
        {
            return Some(png);
        }
    }
    let target = shortcut_target(&shortcut)?;
    encode_icon(wic, resource_icon(&target, 0)?)
}

fn encode_icon(wic: &IWICImagingFactory, icon: ShellIcon) -> Option<Vec<u8>> {
    let bitmap = unsafe { wic.CreateBitmapFromHICON(icon.0) }.ok()?;
    encode_bitmap(wic, &bitmap)
}

fn shell_image(item: &IShellItem, wic: &IWICImagingFactory) -> Option<Vec<u8>> {
    let size = ICON_SIZE as i32;
    let image_factory = item.cast::<IShellItemImageFactory>().ok()?;
    let bitmap = ShellBitmap(unsafe {
        image_factory
            .GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY)
            .ok()?
    });
    let source = unsafe {
        wic.CreateBitmapFromHBITMAP(bitmap.0, Default::default(), WICBitmapUsePremultipliedAlpha)
    }
    .ok()?;
    encode_bitmap(wic, &source)
}

fn shell_icon(item: &IShellItem, wic: &IWICImagingFactory) -> Option<Vec<u8>> {
    let pidl = ShellMemory(unsafe { SHGetIDListFromObject(item) }.ok()?.cast());
    let mut info = SHFILEINFOW::default();
    let result = unsafe {
        SHGetFileInfoW(
            PCWSTR(pidl.0.cast()),
            Default::default(),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_PIDL | SHGFI_ICON,
        )
    };
    if result == 0 || info.hIcon.is_invalid() {
        return None;
    }
    encode_icon(wic, ShellIcon(info.hIcon))
}

fn encode_bitmap(wic: &IWICImagingFactory, source: &IWICBitmapSource) -> Option<Vec<u8>> {
    let (width, height, pixels) = unsafe {
        let rgba = wic.CreateFormatConverter().ok()?;
        rgba.Initialize(
            source,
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
    if pixels.chunks_exact(4).all(|pixel| pixel[3] == 0) {
        return None;
    }
    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(&pixels, width, height, ExtendedColorType::Rgba8)
        .ok()?;
    Some(png)
}

pub(super) fn icon(location: &str) -> Option<Vec<u8>> {
    let _apartment = Apartment::enter().ok()?;
    let wic: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok()?;
    if is_shortcut(Path::new(location)) {
        if let Some(icon) = shortcut_icon(location, &wic) {
            return Some(icon);
        }
    }
    let item =
        unsafe { SHCreateItemFromParsingName(&HSTRING::from(location), None::<&IBindCtx>) }.ok()?;
    shell_image(&item, &wic).or_else(|| shell_icon(&item, &wic))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_exclude_documents_and_uninstallers() {
        assert!(is_application_target(
            Path::new("editor.EXE"),
            "--new-window"
        ));
        assert!(is_application_target(Path::new("explorer.exe"), ""));
        assert!(!is_application_target(Path::new("Manual.pdf"), ""));
        assert!(!is_application_target(Path::new("FAQ.url"), ""));
        assert!(!is_application_target(
            Path::new("msiexec.exe"),
            "/x {GUID}"
        ));
        assert!(!is_application_target(Path::new("unins001.exe"), ""));
        assert!(!is_application_target(
            Path::new("Update.exe"),
            "--uninstall"
        ));
        assert!(!is_application_target(
            Path::new("explorer.exe"),
            r"C:\Documents"
        ));
        assert!(is_packaged_app(
            r"shell:AppsFolder\OpenAI.Codex_2p2nqsd0c76g0!App"
        ));
        assert!(!is_packaged_app("Microsoft.AutoGenerated.Example"));
    }

    #[test]
    fn real_shortcuts_require_an_executable_and_supply_visible_icons() {
        let _apartment = Apartment::enter().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let target = Path::new(&std::env::var("SystemRoot").unwrap()).join("explorer.exe");
        let document = dir.path().join("Manual.txt");
        fs::write(&document, "documentation").unwrap();
        for (name, target) in [("Editor.lnk", target), ("Manual.lnk", document)] {
            let shortcut_path = dir.path().join(name);
            let shortcut: IShellLinkW =
                unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.unwrap();
            unsafe {
                shortcut
                    .SetPath(&HSTRING::from(target.as_os_str()))
                    .unwrap();
                shortcut
                    .cast::<IPersistFile>()
                    .unwrap()
                    .Save(&HSTRING::from(shortcut_path.as_os_str()), true)
                    .unwrap();
            }
            if name == "Editor.lnk" {
                let app = program_entry(&shortcut_path).unwrap();
                let png = icon(&app.location).unwrap();
                let image = image::load_from_memory(&png).unwrap().to_rgba8();
                assert!(image.pixels().any(|pixel| pixel.0[3] > 0));
            } else {
                assert!(program_entry(&shortcut_path).is_none());
            }
        }
    }
}
