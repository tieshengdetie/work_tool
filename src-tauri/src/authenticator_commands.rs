use crate::{
    authenticator::{
        self, AccountInput, AccountUpdate, AuthenticatorStore, ImportReport, Snapshot,
    },
    commands::plugin_access,
    models::{AppResult, AUTHENTICATOR_PLUGIN_ID},
};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use tauri_plugin_clipboard_manager::ClipboardExt;
use zeroize::Zeroizing;

pub struct AuthenticatorContext(pub Mutex<AuthenticatorStore>);
async fn with_store<T: Send + 'static>(
    app: AppHandle,
    f: impl FnOnce(&mut AuthenticatorStore) -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(move || {
        let context = app.state::<AuthenticatorContext>();
        let mut store = context
            .0
            .lock()
            .map_err(|_| "验证器存储暂不可用，请重启应用")?;
        f(&mut store)
    })
    .await
    .map_err(|_| "验证器操作未完成，请重试")?
}
fn notify(app: &AppHandle) {
    let _ = app.emit("authenticator:changed", ());
}

#[tauri::command]
pub async fn authenticator_cancel_migration(
    window: WebviewWindow,
    app: AppHandle,
) -> AppResult<()> {
    plugin_access(&window, AUTHENTICATOR_PLUGIN_ID)?;
    with_store(app.clone(), |store| {
        store.cancel_migration();
        Ok(())
    })
    .await?;
    notify(&app);
    Ok(())
}

#[tauri::command]
pub async fn authenticator_snapshot(window: WebviewWindow, app: AppHandle) -> AppResult<Snapshot> {
    plugin_access(&window, AUTHENTICATOR_PLUGIN_ID)?;
    with_store(app, |store| store.snapshot()).await
}
#[tauri::command]
pub async fn authenticator_add(
    window: WebviewWindow,
    app: AppHandle,
    input: AccountInput,
) -> AppResult<ImportReport> {
    plugin_access(&window, AUTHENTICATOR_PLUGIN_ID)?;
    let result = with_store(app.clone(), move |store| store.add(&input)).await?;
    notify(&app);
    Ok(result)
}
#[tauri::command]
pub async fn authenticator_import_uri(
    window: WebviewWindow,
    app: AppHandle,
    uri: String,
) -> AppResult<ImportReport> {
    plugin_access(&window, AUTHENTICATOR_PLUGIN_ID)?;
    let uri = Zeroizing::new(uri);
    let result = with_store(app.clone(), move |store| store.import_uri(&uri)).await?;
    notify(&app);
    Ok(result)
}
#[tauri::command]
pub async fn authenticator_update(
    window: WebviewWindow,
    app: AppHandle,
    input: AccountUpdate,
) -> AppResult<()> {
    plugin_access(&window, AUTHENTICATOR_PLUGIN_ID)?;
    with_store(app.clone(), move |store| store.update(&input)).await?;
    notify(&app);
    Ok(())
}
#[tauri::command]
pub async fn authenticator_delete(
    window: WebviewWindow,
    app: AppHandle,
    id: String,
) -> AppResult<()> {
    plugin_access(&window, AUTHENTICATOR_PLUGIN_ID)?;
    with_store(app.clone(), move |store| store.remove(&id)).await?;
    notify(&app);
    Ok(())
}
#[tauri::command]
pub async fn authenticator_copy(
    window: WebviewWindow,
    app: AppHandle,
    id: String,
) -> AppResult<()> {
    plugin_access(&window, AUTHENTICATOR_PLUGIN_ID)?;
    let code = with_store(app.clone(), move |store| store.code(&id)).await?;
    app.clipboard()
        .write_secret(code)
        .map_err(|_| "无法写入剪贴板，请重试".into())
}
#[tauri::command]
pub async fn authenticator_import_qr(
    window: WebviewWindow,
    app: AppHandle,
    source: String,
) -> AppResult<Option<ImportReport>> {
    plugin_access(&window, AUTHENTICATOR_PLUGIN_ID)?;
    let image = if source == "file" {
        let Some(file) = rfd::AsyncFileDialog::new()
            .set_parent(&window)
            .set_title("选择认证二维码图片")
            .add_filter("二维码图片", &["png", "jpg", "jpeg", "webp", "bmp", "gif"])
            .pick_file()
            .await
        else {
            return Ok(None);
        };
        let path = file.path().to_owned();
        tauri::async_runtime::spawn_blocking(move || {
            let bytes = authenticator::read_limited(&path, 20 * 1024 * 1024)?;
            let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
                .with_guessed_format()
                .map_err(|_| "无法识别图片格式")?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(8192);
            limits.max_image_height = Some(8192);
            limits.max_alloc = Some(128 * 1024 * 1024);
            reader.limits(limits);
            reader
                .decode()
                .map_err(|_| "图片无法解码或尺寸过大（最大 8192 × 8192）".to_owned())
        })
        .await
        .map_err(|_| "图片读取失败")??
    } else if source == "clipboard" {
        let image = app
            .clipboard()
            .read_image()
            .map_err(|_| "剪贴板没有可读取的图片，请先截取或复制二维码图片")?;
        if image.width() > 8192 || image.height() > 8192 || image.rgba().len() > 128 * 1024 * 1024 {
            return Err("剪贴板图片过大，请只截取二维码区域".into());
        }
        image::DynamicImage::ImageRgba8(
            image::RgbaImage::from_raw(image.width(), image.height(), image.rgba().to_vec())
                .ok_or("剪贴板图片数据无效")?,
        )
    } else {
        return Err("不支持的图片来源".into());
    };
    let report = with_store(app.clone(), move |store| store.import_image(image)).await?;
    notify(&app);
    Ok(Some(report))
}
#[tauri::command]
pub async fn authenticator_backup(
    window: WebviewWindow,
    app: AppHandle,
    password: String,
) -> AppResult<bool> {
    plugin_access(&window, AUTHENTICATOR_PLUGIN_ID)?;
    let password = Zeroizing::new(password);
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .set_title("保存验证器加密备份")
        .set_file_name(format!(
            "WorkTool-Authenticator-{}.wtotp",
            chrono::Local::now().format("%Y%m%d")
        ))
        .add_filter("加密验证器备份", &["wtotp"])
        .save_file()
        .await
    else {
        return Ok(false);
    };
    let path = file.path().to_owned();
    with_store(app, move |store| {
        let bytes = store.backup(&password)?;
        authenticator::atomic_write(&path, &bytes)?;
        Ok(true)
    })
    .await
}
#[tauri::command]
pub async fn authenticator_restore(
    window: WebviewWindow,
    app: AppHandle,
    password: String,
    replace_existing: bool,
) -> AppResult<Option<ImportReport>> {
    plugin_access(&window, AUTHENTICATOR_PLUGIN_ID)?;
    let password = Zeroizing::new(password);
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .set_title("选择验证器加密备份")
        .add_filter("加密验证器备份", &["wtotp"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    let path = file.path().to_owned();
    let report = with_store(app.clone(), move |store| {
        let bytes = authenticator::read_limited(&path, authenticator::MAX_FILE)?;
        store.restore(&bytes, &password, replace_existing)
    })
    .await?;
    notify(&app);
    Ok(Some(report))
}
