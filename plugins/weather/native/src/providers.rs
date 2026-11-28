use crate::{settings::Settings, WeatherResult};
use flate2::read::GzDecoder;
use futures_util::future::join3;
use reqwest::{Client, RequestBuilder, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Read;
use zeroize::Zeroizing;

const AMAP_LOCATION: &str = "https://restapi.amap.com/v3/ip";
const QWEATHER: &str = "和风天气";
const AMAP: &str = "高德地图";

#[derive(Deserialize, Serialize)]
pub struct City {
    id: Value,
    name: String,
    latitude: f64,
    longitude: f64,
    admin1: Option<String>,
    admin2: Option<String>,
    country: Option<String>,
    timezone: Option<String>,
}

#[derive(Deserialize)]
struct Location {
    id: String,
    name: String,
    lat: String,
    lon: String,
    adm1: Option<String>,
    adm2: Option<String>,
    country: Option<String>,
    tz: Option<String>,
}

impl Location {
    fn city(self) -> Option<City> {
        Some(City {
            id: Value::String(self.id),
            name: self.name,
            latitude: self.lat.parse().ok()?,
            longitude: self.lon.parse().ok()?,
            admin1: self.adm1,
            admin2: self.adm2,
            country: self.country,
            timezone: self.tz,
        })
    }
}

pub struct QWeather<'a> {
    client: &'a Client,
    host: &'a str,
    token: Zeroizing<String>,
}

impl<'a> QWeather<'a> {
    pub fn new(client: &'a Client, settings: &'a Settings) -> WeatherResult<Self> {
        if settings.private_key.is_empty() {
            return Err("请先配置和风天气".into());
        }
        Ok(Self {
            client,
            host: &settings.host,
            token: Zeroizing::new(settings.token()?),
        })
    }

    fn get(&self, path: &str) -> RequestBuilder {
        self.client
            .get(format!("https://{}{path}", self.host))
            .bearer_auth(self.token.as_str())
    }

    pub async fn lookup(&self, name: &str, area: Option<&str>) -> WeatherResult<Vec<City>> {
        let mut request = self.get("/geo/v2/city/lookup").query(&[
            ("location", name),
            ("lang", "zh"),
            ("number", "15"),
        ]);
        if let Some(area) = area {
            request = request.query(&[("adm", area), ("range", "cn")]);
        }
        let Some(result) = read(request, QWEATHER, true).await? else {
            return Ok(Vec::new());
        };
        match result.get("code").and_then(Value::as_str) {
            Some("404") => return Ok(Vec::new()),
            Some("200") => {}
            Some(code) if code.len() == 3 && code.bytes().all(|byte| byte.is_ascii_digit()) => {
                return Err(format!("和风天气城市查询失败（{code}）"));
            }
            _ => return Err("和风天气城市查询响应无效".into()),
        }
        let locations: Vec<Location> =
            serde_json::from_value(result.get("location").cloned().unwrap_or_else(|| json!([])))
                .map_err(|_| "和风天气城市数据无法读取")?;
        Ok(locations.into_iter().filter_map(Location::city).collect())
    }

    pub async fn locate(&self, amap_key: &str) -> WeatherResult<City> {
        if amap_key.is_empty() {
            return Err("请先配置高德 Web 服务 Key".into());
        }
        let response = read(
            self.client
                .get(AMAP_LOCATION)
                .query(&[("key", amap_key), ("output", "JSON")]),
            AMAP,
            false,
        )
        .await?
        .unwrap_or_default();
        if response.get("status").and_then(Value::as_str) != Some("1") {
            return Err("高德定位失败，请核对 Web 服务 Key 和配额".into());
        }
        let province = field(&response, "province").ok_or("高德无法定位当前网络所在城市")?;
        let city = field(&response, "city").unwrap_or(province);
        let candidates = self.lookup(city, Some(province)).await?;
        match_city(candidates, province, city)
            .ok_or_else(|| "未能匹配高德定位城市，请手动选择".into())
    }

    pub async fn forecast(&self, city: &City) -> WeatherResult<Value> {
        let (lat, lon) = (city.latitude, city.longitude);
        if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
            return Err("城市经纬度无效".into());
        }
        let request = |kind| {
            self.get(&format!("/weather/v1/{kind}/{lat:.2}/{lon:.2}"))
                .query(&[("localTime", "true"), ("lang", "zh")])
        };
        let (current, daily, hourly) = join3(
            read(request("current"), QWEATHER, false),
            read(request("daily").query(&[("days", "10")]), QWEATHER, false),
            read(request("hourly").query(&[("hours", "24")]), QWEATHER, false),
        )
        .await;
        let current = current?.unwrap_or_default();
        let daily = daily?.unwrap_or_default();
        let hourly_unavailable = hourly.is_err();
        let hourly = hourly.ok().flatten().unwrap_or_default();
        normalize_forecast(city, &current, &daily, &hourly, hourly_unavailable)
    }
}

fn field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

fn match_city(candidates: Vec<City>, province: &str, city: &str) -> Option<City> {
    fn same(a: &str, b: &str) -> bool {
        let trim = |s: &str| s.trim_end_matches(['市', '省']).to_owned();
        trim(a) == trim(b)
    }
    candidates
        .into_iter()
        .filter(|candidate| {
            candidate
                .admin1
                .as_deref()
                .is_some_and(|name| same(name, province))
        })
        .filter_map(|candidate| {
            let rank = if same(&candidate.name, city) {
                0
            } else if candidate
                .admin2
                .as_deref()
                .is_some_and(|name| same(name, city))
            {
                1
            } else {
                return None;
            };
            Some((rank, candidate))
        })
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, city)| city)
}

async fn read(
    request: RequestBuilder,
    service: &str,
    allow_not_found: bool,
) -> WeatherResult<Option<Value>> {
    let response = request.send().await.map_err(|error| {
        if error.is_timeout() {
            format!("连接{service}超时")
        } else {
            format!("无法连接{service}")
        }
    })?;
    let status = response.status();
    if allow_not_found && status == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !status.is_success() {
        return Err(match status.as_u16() {
            401 | 403 if service == QWEATHER => format!(
                "{service}认证失败（HTTP {}），请核对本机配置",
                status.as_u16()
            ),
            429 => format!("{service}请求超过限额"),
            _ => format!("{service}返回 HTTP {}", status.as_u16()),
        });
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|_| format!("无法读取{service}响应"))?;
    let malformed = || format!("{service}返回的数据无法读取");
    let json = if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut plain = Vec::new();
        GzDecoder::new(&bytes[..])
            .take(2 * 1024 * 1024)
            .read_to_end(&mut plain)
            .map_err(|_| malformed())?;
        serde_json::from_slice(&plain)
    } else {
        serde_json::from_slice(&bytes)
    };
    json.map(Some).map_err(|_| malformed())
}

fn date_part(time: &str) -> Option<&str> {
    let date = time.get(..10)?;
    date.bytes()
        .enumerate()
        .all(|(i, byte)| {
            if matches!(i, 4 | 7) {
                byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        })
        .then_some(date)
}

fn offset_seconds(time: &str) -> i32 {
    let Some(suffix) = time.get(time.len().saturating_sub(6)..) else {
        return 0;
    };
    let sign = match suffix.as_bytes().first() {
        Some(b'+') => 1,
        Some(b'-') => -1,
        _ => return 0,
    };
    let Some((hours, minutes)) = suffix[1..].split_once(':') else {
        return 0;
    };
    match (hours.parse::<i32>(), minutes.parse::<i32>()) {
        (Ok(h), Ok(m)) if h <= 23 && m <= 59 => sign * (h * 3600 + m * 60),
        _ => 0,
    }
}

fn percent(value: &Value) -> Option<u64> {
    value
        .as_f64()
        .filter(|v| (0.0..=1.0).contains(v))
        .map(|v| (v * 100.0).round() as u64)
}

fn values<'a>(source: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    source
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn normalize_forecast(
    city: &City,
    current: &Value,
    daily: &Value,
    hourly: &Value,
    hourly_unavailable: bool,
) -> WeatherResult<Value> {
    let time = field(current, "validTime").ok_or("和风天气未返回实况时间")?;
    let local_date = date_part(time).ok_or("和风天气实况时间无效")?;
    let days: Vec<_> = values(daily, "days").filter_map(|day| {
        let date = field(&day["daytime"], "forecastStartTime").or_else(|| field(day, "forecastStartTime"))
            .and_then(date_part)?;
        let probability = percent(&day["daytime"]["precipitation"]["probability"])
            .max(percent(&day["nighttime"]["precipitation"]["probability"]));
        Some(json!({ "date": date, "condition": day["daytime"]["condition"]["text"], "icon": day["daytime"]["condition"]["code"],
            "minimum": day["temperatureMin"]["value"], "maximum": day["temperatureMax"]["value"], "rainProbability": probability }))
    }).collect();
    let hours: Vec<_> = values(hourly, "hours").filter_map(|hour| {
        let at = field(hour, "forecastTime")?;
        Some(json!({ "time": at, "condition": hour["condition"]["text"], "icon": hour["condition"]["code"],
            "temperature": hour["temperature"]["value"], "rainProbability": percent(&hour["precipitation"]["probability"]) }))
    }).collect();
    Ok(json!({
        "localDate": local_date, "timezone": city.timezone, "utcOffsetSeconds": offset_seconds(time),
        "current": { "time": time, "temperature": current["temperature"]["value"], "condition": current["condition"]["text"],
            "icon": current["condition"]["code"], "feelsLike": current["feelsLike"]["value"], "humidity": percent(&current["humidity"]),
            "cloudCover": percent(&current["cloudCover"]), "uvIndex": current["uvIndex"], "wind": current["wind"]["scale"] },
        "days": days, "hours": hours, "hourlyUnavailable": hourly_unavailable
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_qweather_local_dates_and_fractional_precipitation() {
        let city = serde_json::from_value(
            json!({"id":"zh", "name":"珠海", "latitude":22.27, "longitude":113.56}),
        )
        .unwrap();
        let current = json!({"validTime":"2026-11-28T09:15+08:00","condition":{"text":"阴","code":"104"},"humidity":0.65});
        let daily = json!({"days":[{"forecastStartTime":"2026-11-27T22:00+08:00","daytime":{"forecastStartTime":"2026-11-28T07:00+08:00","precipitation":{"probability":0.24}},"nighttime":{"precipitation":{"probability":0.5}}}]});
        let forecast = normalize_forecast(&city, &current, &daily, &Value::Null, false).unwrap();
        assert_eq!(forecast["localDate"], "2026-11-28");
        assert_eq!(forecast["utcOffsetSeconds"], 28800);
        assert_eq!(forecast["current"]["humidity"], 65);
        assert_eq!(forecast["days"][0]["date"], "2026-11-28");
        assert_eq!(forecast["days"][0]["rainProbability"], 50);
        assert!(forecast["days"][0]["minimum"].is_null());
    }

    #[test]
    fn matches_amap_city_within_its_province() {
        let candidates = serde_json::from_value(json!([
            {"id":"1","name":"珠海","latitude":35.8,"longitude":119.9,"admin1":"山东省","admin2":"青岛市"},
            {"id":"2","name":"香洲","latitude":22.2,"longitude":113.6,"admin1":"广东","admin2":"珠海市"},
            {"id":"3","name":"珠海","latitude":22.3,"longitude":113.5,"admin1":"广东","admin2":"珠海市"}
        ])).unwrap();
        assert_eq!(match_city(candidates, "广东省", "珠海市").unwrap().id, "3");
    }
}
