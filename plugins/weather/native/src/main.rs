mod providers;
mod settings;

use reqwest::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use settings::Settings;
use std::{
    io::{self, BufRead, Write},
    time::Duration,
};

type WeatherResult<T> = Result<T, String>;

#[derive(Deserialize)]
struct Request {
    version: u32,
    operation: String,
    args: Value,
}

async fn execute(client: &Client, request: Request) -> WeatherResult<Value> {
    if request.version != 1 {
        return Err("工作进程协议版本不兼容".into());
    }
    let saved = Settings::load()?;
    match request.operation.as_str() {
        "settings" => Ok(saved.summary()),
        "save-settings" => {
            let clear_amap = request
                .args
                .get("clearAmap")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let update: Settings =
                serde_json::from_value(request.args).map_err(|_| "天气接口配置无效")?;
            Ok(update.save(&saved, clear_amap)?.summary())
        }
        "search" => {
            let name = request
                .args
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim();
            if name.is_empty() || name.chars().count() > 100 {
                return Err("城市名称长度须为 1 至 100 个字符".into());
            }
            let service = providers::QWeather::new(client, &saved)?;
            Ok(json!(service.lookup(name, None).await?))
        }
        "locate" => {
            let service = providers::QWeather::new(client, &saved)?;
            Ok(json!(service.locate(&saved.amap_key).await?))
        }
        "forecast" => {
            let city: providers::City =
                serde_json::from_value(request.args).map_err(|_| "城市信息无效")?;
            let service = providers::QWeather::new(client, &saved)?;
            service.forecast(&city).await
        }
        _ => Err("未知的天气查询操作".into()),
    }
}

fn main() -> io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(io::Error::other)?;
    let mut output = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let line = line?;
        let result = match serde_json::from_str(&line) {
            Ok(request) => runtime.block_on(execute(&client, request)),
            Err(_) => Err("工作进程请求格式无效".into()),
        };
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
