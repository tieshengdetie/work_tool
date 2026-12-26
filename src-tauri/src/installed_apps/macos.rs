use super::{AppResult, InstalledApp, ICON_SIZE};
use objc2::{rc::autoreleasepool, runtime::AnyObject, AnyThread};
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSCompositingOperation, NSDeviceRGBColorSpace,
    NSGraphicsContext, NSImageInterpolation, NSWorkspace,
};
use objc2_foundation::{NSBundle, NSDictionary, NSFileManager, NSPoint, NSRect, NSSize, NSString};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub(super) fn scan() -> AppResult<Vec<InstalledApp>> {
    let mut roots = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Library/CoreServices/Applications"),
    ];
    if let Some(home) = dirs::home_dir() {
        roots.insert(0, home.join("Applications"));
    }
    autoreleasepool(|_| {
        let mut apps = vec![];
        let mut seen = BTreeSet::new();
        let files = NSFileManager::defaultManager();
        for root in roots {
            collect(&root, 0, &files, &mut seen, &mut apps);
        }
        if let Some(finder) =
            read_bundle(Path::new("/System/Library/CoreServices/Finder.app"), &files)
        {
            apps.push(finder);
        }
        Ok(apps)
    })
}

fn collect(
    directory: &Path,
    depth: usize,
    files: &NSFileManager,
    seen: &mut BTreeSet<PathBuf>,
    apps: &mut Vec<InstalledApp>,
) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        if is_app(&path) {
            if let Ok(canonical) = path.canonicalize() {
                if seen.insert(canonical) {
                    apps.extend(read_bundle(&path, files));
                }
            }
        } else if depth < 4 && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            collect(&path, depth + 1, files, seen, apps);
        }
    }
}

fn is_app(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
}

#[allow(deprecated)]
fn load_info_plist(path: &Path) -> Option<objc2::rc::Retained<NSDictionary<NSString, AnyObject>>> {
    let plist_path = [
        path.join("Contents/Info.plist"),
        path.join("Info.plist"),
        path.join("WrappedBundle/Info.plist"),
    ]
    .into_iter()
    .find(|candidate| candidate.is_file())?;
    let location = NSString::from_str(plist_path.to_str()?);
    unsafe { NSDictionary::<NSString, AnyObject>::dictionaryWithContentsOfFile(&location) }
}

fn read_bundle(path: &Path, files: &NSFileManager) -> Option<InstalledApp> {
    autoreleasepool(|_| {
        let location = NSString::from_str(path.to_str()?);
        // 直接解析 Info.plist 并在自动释放池末尾立即回收，避免 NSBundle 全局表永久驻留所有应用元数据。
        let (bundle_id, manifest_name, cf_bundle_name) = if let Some(info) = load_info_plist(path) {
            let get_str = |key: &str| -> Option<String> {
                info.objectForKey(&NSString::from_str(key))?
                    .downcast::<NSString>()
                    .ok()
                    .map(|text| text.to_string())
            };
            let id = get_str("CFBundleIdentifier").filter(|id| !id.trim().is_empty())?;
            (id, get_str("CFBundleDisplayName"), get_str("CFBundleName"))
        } else {
            let bundle = NSBundle::bundleWithPath(&location)?;
            let id = bundle.bundleIdentifier()?.to_string();
            let bundle_name = |key: &str| {
                bundle
                    .objectForInfoDictionaryKey(&NSString::from_str(key))?
                    .downcast::<NSString>()
                    .ok()
                    .map(|text| text.to_string())
            };
            (
                id,
                bundle_name("CFBundleDisplayName"),
                bundle_name("CFBundleName"),
            )
        };
        let stem = path.file_stem()?.to_str()?.to_owned();
        let display = files.displayNameAtPath(&location).to_string();
        let display = if is_app(Path::new(&display)) {
            Path::new(&display).file_stem()?.to_str()?.to_owned()
        } else {
            display
        };
        let name = match manifest_name.as_deref() {
            Some(localized) if display == stem && !localized.trim().is_empty() => {
                localized.to_owned()
            }
            _ => display,
        };
        let mut aliases = vec![stem];
        if let Some(alias) = system_alias(&bundle_id) {
            aliases.push(alias.to_owned());
        }
        aliases.push(bundle_id);
        aliases.extend(manifest_name);
        aliases.extend(cf_bundle_name);
        Some(InstalledApp::new(path.to_str()?.to_owned(), name, aliases))
    })
}

// Some built-in apps expose only an English bundle name even in a Chinese session.
fn system_alias(bundle_id: &str) -> Option<&'static str> {
    Some(match bundle_id {
        "com.apple.finder" => "访达",
        "com.apple.calculator" => "计算器",
        "com.apple.TextEdit" => "文本编辑",
        "com.apple.Preview" => "预览",
        "com.apple.Terminal" => "终端",
        "com.apple.ActivityMonitor" => "活动监视器",
        "com.apple.systempreferences" => "系统设置",
        "com.apple.iCal" => "日历",
        "com.apple.Notes" => "备忘录",
        "com.apple.reminders" => "提醒事项",
        "com.apple.mail" => "邮件",
        "com.apple.MobileSMS" => "信息",
        "com.apple.Photos" => "照片",
        "com.apple.Music" => "音乐",
        "com.apple.AppStore" => "应用商店",
        _ => return None,
    })
}

pub(super) fn icon(location: &str) -> Option<Vec<u8>> {
    if !Path::new(location).is_dir() {
        return None;
    }
    autoreleasepool(|_| {
        let icon = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(location));
        let size = ICON_SIZE as isize;
        // AppKit owns the offscreen RGBA buffer when given null image planes.
        let bitmap = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(),
                std::ptr::null_mut(),
                size,
                size,
                8,
                4,
                true,
                false,
                NSDeviceRGBColorSpace,
                0,
                0,
            )
        }?;
        let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap)?;
        let rect = NSRect::new(NSPoint::ZERO, NSSize::new(size as f64, size as f64));

        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&context));
        context.setImageInterpolation(NSImageInterpolation::High);
        unsafe {
            icon.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
                rect,
                NSRect::ZERO,
                NSCompositingOperation::Copy,
                1.0,
                false,
                None,
            );
        }
        NSGraphicsContext::restoreGraphicsState_class();

        let png = unsafe {
            bitmap.representationUsingType_properties(
                NSBitmapImageFileType::PNG,
                &NSDictionary::new(),
            )
        }?;
        Some(png.to_vec())
    })
}

pub(super) fn open(location: &str) -> AppResult<()> {
    let path = Path::new(location);
    if !is_app(path) || !path.is_dir() {
        return Err("应用已移除或移动，请重新搜索".into());
    }
    let status = Command::new("/usr/bin/open")
        .arg(path)
        .output()
        .map_err(|_| "无法向 macOS 提交打开请求")?;
    if !status.status.success() {
        return Err("macOS 无法打开此应用".into());
    }
    Ok(())
}
