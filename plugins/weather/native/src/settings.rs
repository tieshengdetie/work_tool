use crate::WeatherResult;
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use ring::signature::Ed25519KeyPair;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};
use zeroize::{ZeroizeOnDrop, Zeroizing};

const SERVICE: &str = "com.worktool.desktop.weather";
const ACCOUNT: &str = "provider-credentials";

#[derive(Default, Deserialize, Serialize, ZeroizeOnDrop)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub host: String,
    pub developer_id: String,
    pub project_id: String,
    pub credential_id: String,
    pub private_key: String,
    pub amap_key: String,
}

fn entry() -> WeatherResult<keyring::Entry> {
    keyring::Entry::new(SERVICE, ACCOUNT).map_err(|_| "无法打开系统凭据库".into())
}

#[cfg(windows)]
fn save_secret(bytes: &mut [u8]) -> WeatherResult<()> {
    use windows_sys::Win32::Security::Credentials::{
        CredWriteW, CREDENTIALW, CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE,
        CRED_TYPE_GENERIC,
    };
    if bytes.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
        return Err("天气凭据长度超过系统限制".into());
    }
    let mut target: Vec<_> = format!("{ACCOUNT}.{SERVICE}")
        .encode_utf16()
        .chain([0])
        .collect();
    let mut username: Vec<_> = ACCOUNT.encode_utf16().chain([0]).collect();
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_mut_ptr(),
        UserName: username.as_mut_ptr(),
        CredentialBlobSize: bytes.len() as u32,
        CredentialBlob: bytes.as_mut_ptr(),
        // Keep the generic credential on this computer even for roaming profiles.
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    if unsafe { CredWriteW(&credential, 0) } == 0 {
        return Err("无法保存到 Windows 凭据管理器".into());
    }
    Ok(())
}

#[cfg(not(windows))]
fn save_secret(bytes: &mut [u8]) -> WeatherResult<()> {
    entry()?
        .set_secret(bytes)
        .map_err(|_| "无法保存到系统凭据库".into())
}

impl Settings {
    pub fn load() -> WeatherResult<Self> {
        match entry()?.get_secret() {
            Ok(bytes) => serde_json::from_slice(&Zeroizing::new(bytes))
                .map_err(|_| "天气配置无法读取".into()),
            Err(keyring::Error::NoEntry) => Ok(Self::default()),
            Err(_) => Err("无法读取系统凭据库".into()),
        }
    }

    pub fn summary(&self) -> Value {
        json!({ "host": self.host, "developerId": self.developer_id, "projectId": self.project_id,
            "credentialId": self.credential_id, "hasPrivateKey": !self.private_key.is_empty(),
            "hasAmapKey": !self.amap_key.is_empty() })
    }

    pub fn save(mut self, previous: &Self, clear_amap: bool) -> WeatherResult<Self> {
        self.host = self
            .host
            .trim()
            .trim_start_matches("https://")
            .trim_end_matches('/')
            .to_ascii_lowercase();
        self.developer_id = self.developer_id.trim().to_owned();
        self.project_id = self.project_id.trim().to_owned();
        self.credential_id = self.credential_id.trim().to_owned();
        self.private_key = if self.private_key.trim().is_empty() {
            previous.private_key.clone()
        } else {
            self.private_key.trim().to_owned()
        };
        self.amap_key = match (clear_amap, self.amap_key.trim()) {
            (true, _) => String::new(),
            (false, "") => previous.amap_key.clone(),
            (false, key) => key.to_owned(),
        };
        self.validate_identity()?;
        self.signing_key()?;
        if !self.amap_key.is_empty() && !identifier(&self.amap_key) {
            return Err("高德 Web 服务 Key 格式无效".into());
        }
        let mut bytes = Zeroizing::new(serde_json::to_vec(&self).map_err(|_| "天气配置无法编码")?);
        save_secret(&mut bytes)?;
        Ok(self)
    }

    fn validate_identity(&self) -> WeatherResult<()> {
        if !valid_host(&self.host) {
            return Err("请填写和风天气控制台提供的 API Host".into());
        }
        if !(self.developer_id.starts_with('Q')
            && self.developer_id.len() == 10
            && [&self.developer_id, &self.project_id, &self.credential_id]
                .into_iter()
                .all(|v| identifier(v)))
        {
            return Err("请核对和风天气开发者 ID、项目 ID 和凭据 ID".into());
        }
        Ok(())
    }

    fn signing_key(&self) -> WeatherResult<Ed25519KeyPair> {
        let error = "请填写有效的 Ed25519 PKCS#8 私钥";
        let pem = self
            .private_key
            .strip_prefix("-----BEGIN PRIVATE KEY-----")
            .and_then(|pem| pem.strip_suffix("-----END PRIVATE KEY-----"))
            .ok_or(error)?;
        let body = Zeroizing::new(pem.split_ascii_whitespace().collect::<String>());
        let der = Zeroizing::new(STANDARD.decode(body.as_bytes()).map_err(|_| error)?);
        Ed25519KeyPair::from_pkcs8_maybe_unchecked(&der).map_err(|_| error.into())
    }

    pub fn token(&self) -> WeatherResult<String> {
        self.validate_identity()?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "系统时间无效")?
            .as_secs();
        self.token_at(now)
    }

    fn token_at(&self, now: u64) -> WeatherResult<String> {
        let key = self.signing_key()?;
        let header = json!({ "alg": "EdDSA", "kid": self.credential_id });
        let payload = json!({ "iss": self.developer_id, "sub": self.project_id,
            "iat": now.saturating_sub(30), "exp": now + 600 });
        let input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header.to_string()),
            URL_SAFE_NO_PAD.encode(payload.to_string())
        );
        let signature = key.sign(input.as_bytes());
        Ok(format!(
            "{input}.{}",
            URL_SAFE_NO_PAD.encode(signature.as_ref())
        ))
    }
}

fn identifier(value: &str) -> bool {
    !value.is_empty() && value.len() <= 64 && value.bytes().all(|c| c.is_ascii_alphanumeric())
}

fn valid_host(host: &str) -> bool {
    host.len() <= 253
        && host.strip_suffix(".qweatherapi.com").is_some_and(|prefix| {
            prefix.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::{
        rand::SystemRandom,
        signature::{KeyPair, UnparsedPublicKey, ED25519},
    };

    #[test]
    fn signs_qweather_claims_and_excludes_secrets_from_settings_response() {
        let generated = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let key = Ed25519KeyPair::from_pkcs8(generated.as_ref()).unwrap();
        let private_key = format!(
            "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----",
            STANDARD.encode(generated.as_ref())
        );
        let settings = Settings {
            developer_id: "Q12345ABCD".into(),
            project_id: "PROJECT".into(),
            credential_id: "CREDENTIAL".into(),
            private_key,
            amap_key: "testkey".into(),
            host: "account.re.qweatherapi.com".into(),
        };
        let token = settings.token_at(1_700_000_000).unwrap();
        let segments: Vec<_> = token.split('.').collect();
        let decode =
            |part| serde_json::from_slice::<Value>(&URL_SAFE_NO_PAD.decode(part).unwrap()).unwrap();
        assert_eq!(
            decode(segments[0]),
            json!({"alg": "EdDSA", "kid":"CREDENTIAL"})
        );
        assert_eq!(
            decode(segments[1]),
            json!({"iss":"Q12345ABCD","sub":"PROJECT","iat":1699999970_u64,"exp":1700000600_u64})
        );
        let input = format!("{}.{}", segments[0], segments[1]);
        UnparsedPublicKey::new(&ED25519, key.public_key())
            .verify(
                input.as_bytes(),
                &URL_SAFE_NO_PAD.decode(segments[2]).unwrap(),
            )
            .unwrap();
        assert!(settings.summary().get("privateKey").is_none());
        assert!(settings.summary().get("amapKey").is_none());
    }

    #[test]
    fn accepts_regional_hosts_and_rejects_other_origins() {
        assert!(valid_host("account.re.qweatherapi.com"));
        for host in [
            "qweatherapi.com",
            "example.com/qweatherapi.com",
            "account.qweatherapi.com.evil.example",
            "evil.example@account.qweatherapi.com",
        ] {
            assert!(!valid_host(host));
        }
    }
}
