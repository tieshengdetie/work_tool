use crate::{models::AppResult, registry::Package, worker::Workers};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    path::PathBuf,
};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use tauri_plugin_clipboard_manager::ClipboardExt;

const BACKUP_LIMIT: usize = 4 * 1024 * 1024;
const IMAGE_LIMIT: usize = 20 * 1024 * 1024;

pub async fn request(
    package: &Package,
    app: &AppHandle,
    window: &WebviewWindow,
    operation: &str,
    args: Value,
) -> AppResult<Value> {
    let workers = app.state::<Workers>();
    let (method, notify) = match operation {
        "authenticator_snapshot" => ("snapshot", false),
        "authenticator_add" => ("add", true),
        "authenticator_import_uri" => ("uri", true),
        "authenticator_cancel_migration" => ("cancel", true),
        "authenticator_update" => ("update", true),
        "authenticator_delete" => ("delete", true),
        "authenticator_copy" => {
            let code = workers.execute(package, "code", args).await?;
            app.clipboard()
                .write_secret(code.as_str().ok_or("验证码不可用")?.to_owned())
                .map_err(|_| "无法写入剪贴板，请重试")?;
            return Ok(Value::Null);
        }
        "authenticator_import_qr" => {
            let source = args.get("source").and_then(Value::as_str);
            let bytes = match source {
                Some("file") => {
                    let Some(file) = rfd::AsyncFileDialog::new()
                        .set_parent(window)
                        .set_title("选择认证二维码图片")
                        .add_filter("二维码图片", &["png", "jpg", "jpeg", "webp", "bmp", "gif"])
                        .pick_file()
                        .await
                    else {
                        return Ok(Value::Null);
                    };
                    read_file(file.path().into(), IMAGE_LIMIT).await?
                }
                Some("clipboard") => {
                    let image = app
                        .clipboard()
                        .read_image()
                        .map_err(|_| "剪贴板没有可读取的图片")?;
                    if image.width() > 8192
                        || image.height() > 8192
                        || image.rgba().len() > 128 * 1024 * 1024
                    {
                        return Err("剪贴板图片过大，请只截取二维码区域".into());
                    }
                    let image = image.to_owned();
                    tauri::async_runtime::spawn_blocking(move || {
                        let mut out = std::io::Cursor::new(Vec::new());
                        let pixels = image::RgbaImage::from_raw(
                            image.width(),
                            image.height(),
                            image.rgba().to_vec(),
                        )
                        .ok_or("剪贴板图片数据无效")?;
                        pixels
                            .write_to(&mut out, image::ImageFormat::Png)
                            .map_err(|_| "剪贴板图片编码失败")?;
                        let bytes = out.into_inner();
                        if bytes.len() > IMAGE_LIMIT {
                            return Err("剪贴板图片过大，请只截取二维码区域");
                        }
                        Ok(bytes)
                    })
                    .await
                    .map_err(|_| "剪贴板图片读取失败")??
                }
                _ => return Err("不支持的图片来源".into()),
            };
            let output = workers
                .execute(package, "image", json!({ "data": STANDARD.encode(bytes) }))
                .await?;
            let _ = app.emit("authenticator:changed", ());
            return Ok(output);
        }
        "authenticator_backup" => {
            let Some(file) = rfd::AsyncFileDialog::new()
                .set_parent(window)
                .set_title("保存验证器加密备份")
                .set_file_name(format!(
                    "WorkTool-Authenticator-{}.wtotp",
                    chrono::Local::now().format("%Y%m%d")
                ))
                .add_filter("加密验证器备份", &["wtotp"])
                .save_file()
                .await
            else {
                return Ok(json!(false));
            };
            let response = workers.execute(package, "backup", args).await?;
            let data = STANDARD
                .decode(response.as_str().ok_or("无法读取加密备份")?)
                .map_err(|_| "无法读取加密备份")?;
            let path = file.path().to_owned();
            tauri::async_runtime::spawn_blocking(move || write_file(path, data))
                .await
                .map_err(|_| "无法保存加密备份")??;
            return Ok(json!(true));
        }
        "authenticator_restore" => {
            let Some(file) = rfd::AsyncFileDialog::new()
                .set_parent(window)
                .set_title("选择验证器加密备份")
                .add_filter("加密验证器备份", &["wtotp"])
                .pick_file()
                .await
            else {
                return Ok(Value::Null);
            };
            let bytes = read_file(file.path().into(), BACKUP_LIMIT).await?;
            let arguments = json!({ "data": STANDARD.encode(bytes), "password": args["password"], "replaceExisting": args["replaceExisting"] });
            let output = workers.execute(package, "restore", arguments).await?;
            let _ = app.emit("authenticator:changed", ());
            return Ok(output);
        }
        _ => return Err("未知的验证器操作".into()),
    };
    let output = workers.execute(package, method, args).await?;
    if notify {
        let _ = app.emit("authenticator:changed", ());
    }
    Ok(output)
}
async fn read_file(path: PathBuf, limit: usize) -> AppResult<Vec<u8>> {
    tauri::async_runtime::spawn_blocking(move || {
        let file = std::fs::File::open(path).map_err(|_| "无法读取选中的文件")?;
        let mut bytes = Vec::new();
        file.take(limit as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "读取文件失败")?;
        if bytes.len() > limit {
            return Err("文件内容超过大小限制".into());
        }
        Ok(bytes)
    })
    .await
    .map_err(|_| "读取文件失败")?
}
fn write_file(path: PathBuf, data: Vec<u8>) -> AppResult<()> {
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or("无效的备份位置")?)
        .map_err(|_| "无法创建备份文件")?;
    temp.write_all(&data)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|_| "无法保存加密备份")?;
    temp.persist(path).map_err(|_| "无法提交加密备份文件")?;
    Ok(())
}
