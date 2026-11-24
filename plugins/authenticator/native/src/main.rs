mod authenticator;
mod models {
    pub type AppResult<T> = Result<T, String>;
}

use authenticator::{AuthenticatorStore, MAX_FILE};
use base64::{engine::general_purpose::STANDARD, Engine};
use models::AppResult;
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use zeroize::Zeroizing;

#[derive(Deserialize)]
struct Request {
    version: u32,
    operation: String,
    args: Value,
}

fn arg<T: DeserializeOwned>(args: &Value, name: &str) -> AppResult<T> {
    serde_json::from_value(args.get(name).cloned().unwrap_or(Value::Null))
        .map_err(|_| format!("参数无效：{name}"))
}
fn execute(store: &mut AuthenticatorStore, request: Request) -> AppResult<Value> {
    if request.version != 1 {
        return Err("工作进程协议版本不兼容".into());
    }
    let args = &request.args;
    Ok(match request.operation.as_str() {
        "snapshot" => json!(store.snapshot()?),
        "add" => json!(store.add(&arg(args, "input")?)?),
        "uri" => json!(store.import_uri(&Zeroizing::new(arg::<String>(args, "uri")?))?),
        "cancel" => {
            store.cancel_migration();
            Value::Null
        }
        "update" => {
            store.update(&arg(args, "input")?)?;
            Value::Null
        }
        "delete" => {
            store.remove(&arg::<String>(args, "id")?)?;
            Value::Null
        }
        "code" => json!(store.code(&arg::<String>(args, "id")?)?),
        "backup" => {
            let bytes = store.backup(&Zeroizing::new(arg::<String>(args, "password")?))?;
            json!(STANDARD.encode(bytes))
        }
        "restore" => {
            let bytes = decode(args, "data", MAX_FILE)?;
            let password = Zeroizing::new(arg::<String>(args, "password")?);
            json!(store.restore(&bytes, &password, arg(args, "replaceExisting")?)?)
        }
        "image" => {
            let bytes = decode(args, "data", 24 * 1024 * 1024)?;
            let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
                .with_guessed_format()
                .map_err(|_| "无法识别图片格式")?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(8192);
            limits.max_image_height = Some(8192);
            limits.max_alloc = Some(128 * 1024 * 1024);
            reader.limits(limits);
            let image = reader
                .decode()
                .map_err(|_| "图片无法解码或尺寸过大（最大 8192 × 8192）")?;
            json!(store.import_image(image)?)
        }
        _ => return Err("未知的保险库操作".into()),
    })
}
fn decode(args: &Value, name: &str, limit: usize) -> AppResult<Vec<u8>> {
    let data = args
        .get(name)
        .and_then(Value::as_str)
        .ok_or("缺少文件内容")?;
    if data.len() > limit.div_ceil(3) * 4 {
        return Err("文件过大".into());
    }
    let bytes = STANDARD.decode(data).map_err(|_| "文件编码无效")?;
    if bytes.len() > limit {
        return Err("文件过大".into());
    }
    Ok(bytes)
}
fn main() -> std::io::Result<()> {
    let directory = std::env::args_os()
        .nth(1)
        .ok_or_else(|| std::io::Error::other("missing config directory"))?;
    let mut store = AuthenticatorStore::new(directory.into());
    let mut output = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let line = Zeroizing::new(line?);
        if line.len() > 36 * 1024 * 1024 {
            break;
        }
        let result = serde_json::from_str(&line)
            .map_err(|_| "工作进程请求格式无效".into())
            .and_then(|request| execute(&mut store, request));
        let response = match result {
            Ok(data) => json!({ "ok": true, "data": data }),
            Err(error) => json!({ "ok": false, "error": error }),
        };
        serde_json::to_writer(&mut output, &response)?;
        writeln!(output)?;
        output.flush()?;
    }
    Ok(())
}
