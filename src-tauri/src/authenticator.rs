//! Offline TOTP vault. Secrets never enter the shared plugin/MySQL store.
#[path = "authenticator_migration.rs"]
mod migration;
use crate::models::AppResult;
use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{engine::general_purpose::STANDARD, Engine};
use data_encoding::BASE32_NOPAD;
use hmac::{Hmac, Mac};
use migration::{MigrationProgress, PendingMigration};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use zeroize::{Zeroize, Zeroizing};

const VAULT_FORMAT: &str = "worktool-authenticator-v1";
const BACKUP_FORMAT: &str = "worktool-authenticator-backup-v1-argon2id-m65536-t3-p1";
pub const MAX_FILE: usize = 4 * 1024 * 1024;
const MAX_ACCOUNTS: usize = 1000;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Account {
    id: String,
    issuer: String,
    account: String,
    secret: String,
    algorithm: String,
    digits: u32,
    period: u64,
    pinned: bool,
}
impl Drop for Account {
    fn drop(&mut self) {
        self.secret.zeroize();
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Vault {
    accounts: Vec<Account>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountInput {
    pub issuer: String,
    pub account: String,
    pub secret: String,
    pub algorithm: String,
    pub digits: u32,
    pub period: u64,
}
impl Drop for AccountInput {
    fn drop(&mut self) {
        self.secret.zeroize();
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountUpdate {
    pub id: String,
    pub issuer: String,
    pub account: String,
    pub algorithm: String,
    pub digits: u32,
    pub period: u64,
    pub pinned: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    id: String,
    issuer: String,
    account: String,
    algorithm: String,
    digits: u32,
    period: u64,
    pinned: bool,
    code: String,
    valid_until: u64,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub accounts: Vec<AccountView>,
    pub now_ms: u64,
    pub migration: Option<MigrationProgress>,
}
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub added: usize,
    pub duplicates: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub migration: Option<MigrationProgress>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    format: String,
    nonce: String,
    ciphertext: String,
    salt: Option<String>,
}

pub fn now_ms() -> AppResult<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "系统时间无效，请校准系统时间")?
        .as_millis() as u64)
}
fn random_id() -> String {
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn normalize_secret(secret: &str) -> AppResult<String> {
    if secret.len() > 512 {
        return Err("密钥过长".into());
    }
    let normalized = Zeroizing::new(
        secret
            .chars()
            .filter(|c| !c.is_ascii_whitespace())
            .collect::<String>()
            .to_ascii_uppercase(),
    );
    let value = normalized.trim_end_matches('=');
    let decoded = Zeroizing::new(
        BASE32_NOPAD
            .decode(value.as_bytes())
            .map_err(|_| "密钥必须是有效的 Base32（A–Z、2–7），请使用服务提供的密钥")?,
    );
    if decoded.len() < 10 || decoded.len() > 128 {
        return Err("密钥长度须为 10～128 字节，请检查是否复制完整".into());
    }
    Ok(BASE32_NOPAD.encode(&decoded))
}
fn validate_settings(
    issuer: &str,
    account: &str,
    algorithm: &str,
    digits: u32,
    period: u64,
) -> AppResult<()> {
    if account.trim().is_empty()
        || account.chars().count() > 200
        || issuer.chars().count() > 100
        || issuer.chars().chain(account.chars()).any(char::is_control)
    {
        return Err("请填写账号（最多 200 字），服务名称最多 100 字，且不能含控制字符".into());
    }
    if !matches!(algorithm, "SHA1" | "SHA256" | "SHA512") {
        return Err("仅支持 SHA1、SHA256、SHA512 算法".into());
    }
    if !matches!(digits, 6 | 8) {
        return Err("验证码位数仅支持 6 或 8".into());
    }
    if !(1..=86400).contains(&period) {
        return Err("刷新周期须为 1～86400 秒".into());
    }
    Ok(())
}
fn manual(input: &AccountInput) -> AppResult<Account> {
    let algorithm = input.algorithm.to_ascii_uppercase();
    validate_settings(
        &input.issuer,
        &input.account,
        &algorithm,
        input.digits,
        input.period,
    )?;
    Ok(Account {
        id: random_id(),
        issuer: input.issuer.trim().into(),
        account: input.account.trim().into(),
        secret: normalize_secret(&input.secret)?,
        algorithm,
        digits: input.digits,
        period: input.period,
        pinned: false,
    })
}
fn parse_uri(uri: &str) -> AppResult<Account> {
    if uri.len() > 8192 {
        return Err("认证链接过长".into());
    }
    let url = tauri::Url::parse(uri.trim()).map_err(|_| "不是有效的 otpauth 认证链接")?;
    if url.scheme() != "otpauth" || url.host_str() != Some("totp") {
        return Err("支持 otpauth://totp/ 认证链接和 Google 迁移链接，暂不支持 HOTP".into());
    }
    if !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.fragment().is_some()
    {
        return Err("认证链接格式不正确".into());
    }
    let label = percent_encoding::percent_decode_str(url.path().trim_start_matches('/'))
        .decode_utf8()
        .map_err(|_| "认证链接的账号编码无效")?;
    let (label_issuer, account) = label
        .split_once(':')
        .map(|(a, b)| (a.trim(), b.trim()))
        .unwrap_or(("", label.trim()));
    let mut params = BTreeMap::new();
    for (key, value) in url.query_pairs() {
        if params.insert(key.to_string(), value.to_string()).is_some() {
            return Err("认证链接包含重复参数".into());
        }
    }
    let issuer = params
        .get("issuer")
        .map(|s| s.trim())
        .unwrap_or(label_issuer);
    if !label_issuer.is_empty() && !issuer.is_empty() && issuer != label_issuer {
        return Err("链接内的服务名称与 issuer 不一致".into());
    }
    let input = AccountInput {
        issuer: issuer.into(),
        account: account.into(),
        secret: params.remove("secret").ok_or("认证链接缺少 secret 密钥")?,
        algorithm: params.remove("algorithm").unwrap_or_else(|| "SHA1".into()),
        digits: params
            .remove("digits")
            .map(|s| s.parse::<u32>().map_err(|_| "位数格式不正确"))
            .transpose()?
            .unwrap_or(6),
        period: params
            .remove("period")
            .map(|s| s.parse::<u64>().map_err(|_| "周期格式不正确"))
            .transpose()?
            .unwrap_or(30),
    };
    // URL query values can contain secrets, so clear them as soon as parsing finishes.
    for value in params.values_mut() {
        value.zeroize();
    }
    manual(&input)
}
fn code_at(account: &Account, seconds: u64) -> AppResult<String> {
    let secret = Zeroizing::new(
        BASE32_NOPAD
            .decode(account.secret.as_bytes())
            .map_err(|_| "账号密钥损坏")?,
    );
    let counter = (seconds / account.period).to_be_bytes();
    macro_rules! sign {
        ($hash:ty) => {{
            let mut mac = <Hmac<$hash> as Mac>::new_from_slice(&secret)
                .map_err(|_| "无法初始化验证码算法")?;
            mac.update(&counter);
            mac.finalize().into_bytes().to_vec()
        }};
    }
    let hash = Zeroizing::new(match account.algorithm.as_str() {
        "SHA1" => sign!(sha1::Sha1),
        "SHA256" => sign!(sha2::Sha256),
        "SHA512" => sign!(sha2::Sha512),
        _ => return Err("不支持的验证码算法".into()),
    });
    let offset = (hash[hash.len() - 1] & 15) as usize;
    let value = u32::from_be_bytes(
        hash[offset..offset + 4]
            .try_into()
            .map_err(|_| "验证码计算失败")?,
    ) & 0x7fff_ffff;
    Ok(format!(
        "{:0width$}",
        value % 10u32.pow(account.digits),
        width = account.digits as usize
    ))
}
fn encrypt(bytes: &[u8], key: &[u8], format: &str, salt: Option<String>) -> AppResult<Envelope> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| "加密密钥无效")?;
    let mut nonce = [0u8; 12];
    OsRng.fill_bytes(&mut nonce);
    let ciphertext = cipher
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: bytes,
                aad: format.as_bytes(),
            },
        )
        .map_err(|_| "加密失败")?;
    Ok(Envelope {
        format: format.into(),
        nonce: STANDARD.encode(nonce),
        ciphertext: STANDARD.encode(ciphertext),
        salt,
    })
}
fn decrypt(envelope: &Envelope, key: &[u8], format: &str) -> AppResult<Zeroizing<Vec<u8>>> {
    if envelope.format != format {
        return Err("不支持的数据版本或文件类型".into());
    }
    let nonce = STANDARD
        .decode(&envelope.nonce)
        .map_err(|_| "加密文件格式无效")?;
    if nonce.len() != 12 {
        return Err("加密文件格式无效".into());
    }
    let ciphertext = STANDARD
        .decode(&envelope.ciphertext)
        .map_err(|_| "加密文件格式无效")?;
    Aes256Gcm::new_from_slice(key)
        .map_err(|_| "加密密钥无效")?
        .decrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: &ciphertext,
                aad: format.as_bytes(),
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| "无法解密：密码不正确、系统密钥已丢失或文件被修改".into())
}
fn password_key(password: &str, salt: &[u8]) -> AppResult<Zeroizing<[u8; 32]>> {
    if password.len() < 12 || password.len() > 1024 {
        return Err("备份密码须为 12～1024 字节，请使用较长的独立密码".into());
    }
    if salt.len() != 16 {
        return Err("备份盐值无效".into());
    }
    let params = Params::new(65536, 3, 1, Some(32)).map_err(|_| "无法初始化备份加密参数")?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|_| "无法派生备份加密密钥")?;
    Ok(key)
}
pub fn read_limited(path: &Path, max: usize) -> AppResult<Vec<u8>> {
    use std::io::Read;
    let file = fs::File::open(path).map_err(|_| "无法读取文件，请检查权限")?;
    let mut bytes = Vec::new();
    file.take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "读取文件失败")?;
    if bytes.len() > max {
        return Err("文件过大，无法导入".into());
    }
    Ok(bytes)
}
pub fn atomic_write(path: &Path, bytes: &[u8]) -> AppResult<()> {
    let parent = path.parent().ok_or("文件目录无效")?;
    fs::create_dir_all(parent).map_err(|_| "无法创建文件目录")?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|_| "无法创建临时文件")?;
    file.write_all(bytes)
        .and_then(|_| file.as_file().sync_all())
        .map_err(|_| "写入失败，原有数据未修改")?;
    file.persist(path).map_err(|_| "保存失败，请检查文件权限")?;
    Ok(())
}

pub struct AuthenticatorStore {
    path: PathBuf,
    key_account: String,
    key: Option<Zeroizing<Vec<u8>>>,
    pending_migration: Option<PendingMigration>,
}
impl AuthenticatorStore {
    pub fn new(directory: PathBuf) -> Self {
        let digest = format!(
            "{:x}",
            Sha256::digest(directory.to_string_lossy().as_bytes())
        );
        Self {
            path: directory.join("authenticator-vault.enc"),
            key_account: format!("authenticator-key-{}", &digest[..24]),
            key: None,
            pending_migration: None,
        }
    }
    fn key(&mut self, create: bool) -> AppResult<&[u8]> {
        if self.key.is_none() {
            let entry =
                keyring::Entry::new("com.worktool.desktop.authenticator", &self.key_account)
                    .map_err(|_| "系统凭据存储不可用")?;
            let key = match entry.get_secret() {
                Ok(key) if key.len() == 32 => key,
                Ok(_) => return Err("验证器系统密钥损坏，请从加密备份恢复".into()),
                Err(keyring::Error::NoEntry) if create && !self.path.exists() => {
                    let mut key = vec![0u8; 32];
                    OsRng.fill_bytes(&mut key);
                    entry
                        .set_secret(&key)
                        .map_err(|_| "无法保存系统密钥，账号未保存")?;
                    key
                }
                Err(keyring::Error::NoEntry) => {
                    return Err("验证器系统密钥已丢失。请保留原文件，并从加密备份恢复".into())
                }
                Err(_) => return Err("无法访问系统凭据，请解锁系统钥匙串或凭据存储后重试".into()),
            };
            self.key = Some(Zeroizing::new(key));
        }
        self.key
            .as_deref()
            .map(|key| key.as_slice())
            .ok_or_else(|| "无法取得系统密钥".into())
    }
    fn load(&mut self) -> AppResult<Vault> {
        if !self.path.try_exists().map_err(|_| "无法访问验证器文件")? {
            return Ok(Vault::default());
        }
        let envelope: Envelope = serde_json::from_slice(&read_limited(&self.path, MAX_FILE)?)
            .map_err(|_| "验证器文件损坏，请从备份恢复")?;
        let bytes = decrypt(&envelope, self.key(false)?, VAULT_FORMAT)?;
        let vault: Vault = serde_json::from_slice(&bytes).map_err(|_| "验证器数据格式无效")?;
        validate_vault(&vault)?;
        Ok(vault)
    }
    fn save(&mut self, vault: &Vault) -> AppResult<()> {
        validate_vault(vault)?;
        let bytes = Zeroizing::new(serde_json::to_vec(vault).map_err(|_| "无法序列化验证器数据")?);
        let envelope = encrypt(&bytes, self.key(true)?, VAULT_FORMAT, None)?;
        atomic_write(
            &self.path,
            &serde_json::to_vec(&envelope).map_err(|_| "无法序列化加密文件")?,
        )
    }
    pub fn snapshot(&mut self) -> AppResult<Snapshot> {
        self.expire_migration();
        let time = now_ms()?;
        let vault = self.load()?;
        let accounts = vault
            .accounts
            .iter()
            .map(|a| {
                Ok(AccountView {
                    id: a.id.clone(),
                    issuer: a.issuer.clone(),
                    account: a.account.clone(),
                    algorithm: a.algorithm.clone(),
                    digits: a.digits,
                    period: a.period,
                    pinned: a.pinned,
                    code: code_at(a, time / 1000)?,
                    valid_until: ((time / 1000 / a.period + 1) * a.period) * 1000,
                })
            })
            .collect::<AppResult<Vec<_>>>()?;
        Ok(Snapshot {
            accounts,
            now_ms: time,
            migration: self
                .pending_migration
                .as_ref()
                .map(|session| session.progress(time)),
        })
    }
    pub fn add(&mut self, input: &AccountInput) -> AppResult<ImportReport> {
        self.merge(vec![manual(input)?])
    }
    pub fn import_uri(&mut self, uri: &str) -> AppResult<ImportReport> {
        self.import_parsed(vec![migration::parse(uri)?])
    }
    fn expire_migration(&mut self) {
        if self
            .pending_migration
            .as_ref()
            .is_some_and(|session| session.expired())
        {
            self.pending_migration = None;
        }
    }
    pub fn cancel_migration(&mut self) {
        self.pending_migration = None;
    }
    fn import_parsed(&mut self, imports: Vec<migration::ParsedImport>) -> AppResult<ImportReport> {
        let time = now_ms()?;
        self.expire_migration();
        let mut staged = self.pending_migration.clone();
        let complete = migration::stage(&mut staged, imports)?;
        let mut report = self.merge(complete)?;
        self.pending_migration = staged;
        report.migration = self
            .pending_migration
            .as_ref()
            .map(|session| session.progress(time));
        Ok(report)
    }
    fn merge(&mut self, incoming: Vec<Account>) -> AppResult<ImportReport> {
        let mut vault = self.load()?;
        let mut report = ImportReport::default();
        for mut account in incoming {
            if vault.accounts.iter().any(|a| same_credential(a, &account)) {
                report.duplicates += 1;
            } else {
                account.id = random_id();
                vault.accounts.push(account);
                report.added += 1;
            }
        }
        if report.added > 0 {
            self.save(&vault)?;
        }
        Ok(report)
    }
    pub fn update(&mut self, input: &AccountUpdate) -> AppResult<()> {
        validate_settings(
            &input.issuer,
            &input.account,
            &input.algorithm,
            input.digits,
            input.period,
        )?;
        let mut vault = self.load()?;
        let account = vault
            .accounts
            .iter_mut()
            .find(|a| a.id == input.id)
            .ok_or("该账号已删除，请刷新后重试")?;
        account.issuer = input.issuer.trim().into();
        account.account = input.account.trim().into();
        account.algorithm = input.algorithm.clone();
        account.digits = input.digits;
        account.period = input.period;
        account.pinned = input.pinned;
        if vault.accounts.iter().enumerate().any(|(i, a)| {
            vault
                .accounts
                .iter()
                .skip(i + 1)
                .any(|b| same_credential(a, b))
        }) {
            return Err("相同密钥和参数的账号已存在".into());
        }
        self.save(&vault)
    }
    pub fn remove(&mut self, id: &str) -> AppResult<()> {
        let mut vault = self.load()?;
        let before = vault.accounts.len();
        vault.accounts.retain(|a| a.id != id);
        if vault.accounts.len() == before {
            return Err("该账号已删除，请刷新后重试".into());
        }
        self.save(&vault)
    }
    pub fn code(&mut self, id: &str) -> AppResult<String> {
        let vault = self.load()?;
        let account = vault
            .accounts
            .iter()
            .find(|a| a.id == id)
            .ok_or("账号不存在")?;
        code_at(account, now_ms()? / 1000)
    }
    pub fn backup(&mut self, password: &str) -> AppResult<Vec<u8>> {
        let vault = self.load()?;
        if vault.accounts.is_empty() {
            return Err("暂无账号可备份".into());
        }
        let mut salt = [0u8; 16];
        OsRng.fill_bytes(&mut salt);
        let key = password_key(password, &salt)?;
        let bytes = Zeroizing::new(serde_json::to_vec(&vault).map_err(|_| "无法生成备份")?);
        let envelope = encrypt(
            &bytes,
            key.as_ref(),
            BACKUP_FORMAT,
            Some(STANDARD.encode(salt)),
        )?;
        serde_json::to_vec_pretty(&envelope).map_err(|_| "无法生成加密备份".into())
    }
    pub fn restore(
        &mut self,
        bytes: &[u8],
        password: &str,
        replace_existing: bool,
    ) -> AppResult<ImportReport> {
        if bytes.len() > MAX_FILE {
            return Err("备份文件过大".into());
        }
        let envelope: Envelope =
            serde_json::from_slice(bytes).map_err(|_| "不是有效的验证器备份")?;
        if envelope.format != BACKUP_FORMAT {
            return Err("不是受支持的验证器备份版本".into());
        }
        let salt = STANDARD
            .decode(envelope.salt.as_deref().ok_or("备份缺少盐值")?)
            .map_err(|_| "备份盐值无效")?;
        let key = password_key(password, &salt)?;
        let plaintext = decrypt(&envelope, key.as_ref(), BACKUP_FORMAT)?;
        let vault: Vault = serde_json::from_slice(&plaintext).map_err(|_| "备份数据无效")?;
        validate_vault(&vault)?;
        if !replace_existing {
            return self.merge(vault.accounts);
        }
        // Explicit disaster recovery: authenticate the backup before changing any local data.
        // Keep the old ciphertext even when its OS key has been lost.
        if self.path.try_exists().map_err(|_| "无法访问原验证器文件")? {
            let old = read_limited(&self.path, MAX_FILE)?;
            let archive = self
                .path
                .with_file_name(format!("authenticator-vault-recovery-{}.enc", random_id()));
            atomic_write(&archive, &old)?;
        }
        if self.key.is_none() {
            let entry =
                keyring::Entry::new("com.worktool.desktop.authenticator", &self.key_account)
                    .map_err(|_| "系统凭据存储不可用")?;
            let key = match entry.get_secret() {
                Ok(key) if key.len() == 32 => key,
                Ok(_) | Err(keyring::Error::NoEntry) => {
                    let mut key = vec![0u8; 32];
                    OsRng.fill_bytes(&mut key);
                    entry
                        .set_secret(&key)
                        .map_err(|_| "无法保存恢复后的系统密钥")?;
                    key
                }
                Err(_) => return Err("请先解锁系统凭据存储，再执行恢复".into()),
            };
            self.key = Some(Zeroizing::new(key));
        }
        let mut recovered = Vault::default();
        let mut report = ImportReport::default();
        for mut account in vault.accounts {
            if recovered
                .accounts
                .iter()
                .any(|a| same_credential(a, &account))
            {
                report.duplicates += 1;
            } else {
                account.id = random_id();
                recovered.accounts.push(account);
                report.added += 1;
            }
        }
        self.save(&recovered)?;
        self.pending_migration = None;
        Ok(report)
    }
    pub fn import_image(&mut self, image: image::DynamicImage) -> AppResult<ImportReport> {
        let mut prepared = rqrr::PreparedImage::prepare(image.to_luma8());
        let grids = prepared.detect_grids();
        let mut imports = Vec::new();
        let mut invalid = false;
        for grid in grids {
            if let Ok((_, content)) = grid.decode() {
                let content = Zeroizing::new(content);
                if content.starts_with("otpauth:") || content.starts_with("otpauth-migration:") {
                    imports.push(migration::parse(&content)?);
                } else {
                    invalid = true;
                }
            }
        }
        if imports.is_empty() {
            return Err(if invalid {
                "二维码不是 TOTP 认证二维码或 Google Authenticator 迁移二维码"
            } else {
                "未识别到二维码，请选择清晰、完整的二维码图片"
            }
            .into());
        }
        self.import_parsed(imports)
    }
}
fn same_credential(a: &Account, b: &Account) -> bool {
    a.secret == b.secret
        && a.algorithm == b.algorithm
        && a.digits == b.digits
        && a.period == b.period
}
fn validate_vault(vault: &Vault) -> AppResult<()> {
    if vault.accounts.len() > MAX_ACCOUNTS {
        return Err("最多支持 1000 个账号".into());
    }
    let mut ids = std::collections::HashSet::new();
    for account in &vault.accounts {
        validate_settings(
            &account.issuer,
            &account.account,
            &account.algorithm,
            account.digits,
            account.period,
        )?;
        if normalize_secret(&account.secret)? != account.secret
            || account.id.len() != 32
            || !ids.insert(&account.id)
        {
            return Err("账号数据无效".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input() -> AccountInput {
        AccountInput {
            issuer: "Example".into(),
            account: "alice@example.com".into(),
            secret: "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ".into(),
            algorithm: "SHA1".into(),
            digits: 6,
            period: 30,
        }
    }
    fn store(path: &Path) -> AuthenticatorStore {
        let mut store = AuthenticatorStore::new(path.into());
        store.key = Some(Zeroizing::new(vec![42; 32]));
        store
    }
    #[test]
    fn rfc6238_appendix_b_all_hashes_and_leading_zeros() {
        let times = [
            59,
            1111111109,
            1111111111,
            1234567890,
            2000000000,
            20000000000,
        ];
        let vectors = [
            (
                "SHA1",
                "12345678901234567890",
                [
                    "94287082", "07081804", "14050471", "89005924", "69279037", "65353130",
                ],
            ),
            (
                "SHA256",
                "12345678901234567890123456789012",
                [
                    "46119246", "68084774", "67062674", "91819424", "90698825", "77737706",
                ],
            ),
            (
                "SHA512",
                "1234567890123456789012345678901234567890123456789012345678901234",
                [
                    "90693936", "25091201", "99943326", "93441116", "38618901", "47863826",
                ],
            ),
        ];
        for (algorithm, secret, expected) in vectors {
            let mut account = manual(&input()).unwrap();
            account.algorithm = algorithm.into();
            account.secret = BASE32_NOPAD.encode(secret.as_bytes());
            account.digits = 8;
            for (time, code) in times.iter().zip(expected) {
                assert_eq!(code_at(&account, *time).unwrap(), code);
            }
        }
        let account = manual(&input()).unwrap();
        assert_eq!(code_at(&account, 59).unwrap(), "287082");
        assert_eq!(
            code_at(&account, 0).unwrap(),
            code_at(&account, 29).unwrap()
        );
        assert_ne!(
            code_at(&account, 29).unwrap(),
            code_at(&account, 30).unwrap()
        );
    }
    #[test]
    fn uri_decodes_labels_and_preserves_non_default_parameters() {
        let a = parse_uri("otpauth://totp/Example%3Aalice%40example.com?secret=gezdgnbvgy3tqojqgezdgnbvgy3tqojq&issuer=Example&algorithm=SHA256&digits=8&period=60").unwrap();
        assert_eq!(
            (&*a.account, &*a.algorithm, a.digits, a.period),
            ("alice@example.com", "SHA256", 8, 60)
        );
        for uri in [
            "otpauth://hotp/test?secret=ABC",
            "otpauth://totp/test?secret=ABC",
            "otpauth://totp/test?digits=6&digits=8",
            "https://example.com",
            "otpauth://totp/A:b?issuer=B&secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ",
        ] {
            assert!(parse_uri(uri).is_err());
        }
    }
    #[test]
    fn vault_is_encrypted_persists_and_never_returns_secret() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = store(dir.path());
        vault.add(&input()).unwrap();
        let disk = fs::read_to_string(&vault.path).unwrap();
        assert!(!disk.contains(&input().secret));
        assert!(!disk.contains("alice"));
        let mut reopened = store(dir.path());
        let snapshot = serde_json::to_string(&reopened.snapshot().unwrap()).unwrap();
        assert!(snapshot.contains("alice@example.com"));
        assert!(!snapshot.contains("secret"));
        assert!(!snapshot.contains(&input().secret));
        assert_eq!(reopened.add(&input()).unwrap().duplicates, 1);
        assert_eq!(reopened.snapshot().unwrap().accounts.len(), 1);
        reopened.key = Some(Zeroizing::new(vec![1; 32]));
        assert!(reopened.snapshot().is_err());
    }
    #[test]
    fn encrypted_backups_restore_merge_and_reject_wrong_password_or_tampering() {
        let dir = tempfile::tempdir().unwrap();
        let mut source = store(dir.path());
        source.add(&input()).unwrap();
        let bytes = source.backup("long-password-for-test").unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains(&input().secret));
        let target_dir = tempfile::tempdir().unwrap();
        let mut target = store(target_dir.path());
        assert!(target
            .restore(&bytes, "wrong-password-for-test", false)
            .is_err());
        assert!(!target.path.exists());
        assert_eq!(
            target
                .restore(&bytes, "long-password-for-test", false)
                .unwrap()
                .added,
            1
        );
        assert_eq!(
            target
                .restore(&bytes, "long-password-for-test", false)
                .unwrap()
                .duplicates,
            1
        );
        let mut envelope: Envelope = serde_json::from_slice(&bytes).unwrap();
        let mut ciphertext = STANDARD.decode(&envelope.ciphertext).unwrap();
        ciphertext[0] ^= 1;
        envelope.ciphertext = STANDARD.encode(ciphertext);
        assert!(target
            .restore(
                &serde_json::to_vec(&envelope).unwrap(),
                "long-password-for-test",
                false
            )
            .is_err());
        assert_eq!(target.snapshot().unwrap().accounts.len(), 1);
        fs::write(&target.path, b"corrupted-vault").unwrap();
        assert!(target
            .restore(&bytes, "wrong-password-for-test", true)
            .is_err());
        assert_eq!(fs::read(&target.path).unwrap(), b"corrupted-vault");
        assert!(target
            .restore(&bytes, "long-password-for-test", false)
            .is_err());
        assert_eq!(
            target
                .restore(&bytes, "long-password-for-test", true)
                .unwrap()
                .added,
            1
        );
        assert_eq!(target.snapshot().unwrap().accounts.len(), 1);
        let archived = fs::read_dir(target_dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .find(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("authenticator-vault-recovery-")
            })
            .unwrap();
        assert_eq!(fs::read(archived.path()).unwrap(), b"corrupted-vault");
    }
    #[test]
    fn corrupt_vault_cannot_be_overwritten_by_add() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = store(dir.path());
        fs::write(&vault.path, b"damaged").unwrap();
        assert!(vault.add(&input()).is_err());
        assert_eq!(fs::read(&vault.path).unwrap(), b"damaged");
    }
    #[test]
    fn qr_pixels_import_a_real_totp_account_and_deduplicate() {
        let uri = format!(
            "otpauth://totp/Example:alice%40example.com?secret={}&issuer=Example",
            input().secret
        );
        let qr = qrcode::QrCode::new(uri.as_bytes()).unwrap();
        let width = qr.width() as u32;
        let pixels = image::GrayImage::from_fn((width + 8) * 6, (width + 8) * 6, |x, y| {
            let (x, y) = (x / 6, y / 6);
            let dark = x >= 4
                && y >= 4
                && x < width + 4
                && y < width + 4
                && qr[((x - 4) as usize, (y - 4) as usize)] == qrcode::Color::Dark;
            image::Luma([if dark { 0 } else { 255 }])
        });
        let dir = tempfile::tempdir().unwrap();
        let mut vault = store(dir.path());
        assert_eq!(
            vault
                .import_image(image::DynamicImage::ImageLuma8(pixels.clone()))
                .unwrap()
                .added,
            1
        );
        assert_eq!(
            vault
                .import_image(image::DynamicImage::ImageLuma8(pixels))
                .unwrap()
                .duplicates,
            1
        );
        assert_eq!(
            vault.snapshot().unwrap().accounts[0].account,
            "alice@example.com"
        );
        assert!(vault
            .import_image(image::DynamicImage::ImageLuma8(
                image::GrayImage::from_pixel(100, 100, image::Luma([255]))
            ))
            .is_err());
    }
    #[test]
    fn editing_preserves_secret_and_delete_survives_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = store(dir.path());
        vault.add(&input()).unwrap();
        let id = vault.snapshot().unwrap().accounts[0].id.clone();
        let update = AccountUpdate {
            id: id.clone(),
            issuer: "Renamed".into(),
            account: "new@example.com".into(),
            algorithm: "SHA256".into(),
            digits: 8,
            period: 60,
            pinned: true,
        };
        vault.update(&update).unwrap();
        let mut reopened = store(dir.path());
        let snapshot = reopened.snapshot().unwrap();
        assert_eq!(snapshot.accounts[0].issuer, "Renamed");
        assert!(snapshot.accounts[0].pinned);
        assert_eq!(snapshot.accounts[0].code.len(), 8);
        assert_eq!(snapshot.accounts[0].period, 60);
        assert_eq!(reopened.load().unwrap().accounts[0].secret, input().secret);
        reopened.remove(&id).unwrap();
        assert!(store(dir.path()).snapshot().unwrap().accounts.is_empty());
    }
    #[test]
    #[ignore = "仅操作临时目录及其独立的系统凭据，需访问系统凭据库"]
    fn native_keyring_roundtrip_and_lost_key_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = AuthenticatorStore::new(dir.path().into());
        let entry =
            keyring::Entry::new("com.worktool.desktop.authenticator", &vault.key_account).unwrap();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            vault.add(&input()).unwrap();
            let mut reopened = AuthenticatorStore::new(dir.path().into());
            assert_eq!(reopened.snapshot().unwrap().accounts.len(), 1);
            let backup = reopened.backup("native-test-backup-password").unwrap();
            entry.delete_credential().unwrap();
            let mut lost = AuthenticatorStore::new(dir.path().into());
            assert!(lost.snapshot().is_err());
            assert!(lost
                .restore(&backup, "native-test-backup-password", false)
                .is_err());
            assert_eq!(
                lost.restore(&backup, "native-test-backup-password", true)
                    .unwrap()
                    .added,
                1
            );
            assert_eq!(
                AuthenticatorStore::new(dir.path().into())
                    .snapshot()
                    .unwrap()
                    .accounts
                    .len(),
                1
            );
        }));
        let _ = entry.delete_credential();
        if let Err(error) = result {
            std::panic::resume_unwind(error);
        }
    }
}
