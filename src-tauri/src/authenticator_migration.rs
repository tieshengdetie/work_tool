//! Google Authenticator transfer QR schema (wire-compatible protobuf).
//! Field numbers: https://github.com/beemdevelopment/Aegis/blob/master/app/src/main/proto/google_auth.proto
//! Decoding is entirely local; neither payloads nor account secrets are returned to the WebView.
use super::{manual, parse_uri, Account, AccountInput, AppResult, BASE32_NOPAD, MAX_ACCOUNTS};
use base64::{
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD},
    Engine,
};
use prost::Message;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
use zeroize::{Zeroize, Zeroizing};

const MAX_PARTS: usize = 100;
const SESSION_TTL: Duration = Duration::from_secs(600);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationProgress {
    pub received: usize,
    pub total: usize,
    pub missing: Vec<usize>,
    pub expires_at: u64,
}

// Numeric enum values deliberately remain integers: unknown values must be rejected,
// rather than silently converted to SHA1, six digits, or TOTP.
#[derive(prost::Message)]
struct Payload {
    #[prost(message, repeated, tag = "1")]
    accounts: Vec<Parameters>,
    #[prost(int32, tag = "2")]
    version: i32,
    #[prost(int32, tag = "3")]
    batch_size: i32,
    #[prost(int32, tag = "4")]
    batch_index: i32,
    #[prost(int32, tag = "5")]
    batch_id: i32,
}
#[derive(prost::Message)]
struct Parameters {
    #[prost(bytes = "vec", tag = "1")]
    secret: Vec<u8>,
    #[prost(string, tag = "2")]
    name: String,
    #[prost(string, tag = "3")]
    issuer: String,
    #[prost(int32, tag = "4")]
    algorithm: i32,
    #[prost(int32, tag = "5")]
    digits: i32,
    #[prost(int32, tag = "6")]
    otp_type: i32,
    #[prost(int64, tag = "7")]
    counter: i64,
}
impl Drop for Parameters {
    fn drop(&mut self) {
        self.secret.zeroize();
    }
}

pub(super) enum ParsedImport {
    Standard(Account),
    Google(GooglePart),
}
pub(super) struct GooglePart {
    version: i32,
    batch_id: i32,
    total: usize,
    index: usize,
    fingerprint: [u8; 32],
    accounts: Vec<Account>,
}
#[derive(Clone)]
struct StoredPart {
    fingerprint: [u8; 32],
    accounts: Vec<Account>,
}
#[derive(Clone)]
pub(super) struct PendingMigration {
    version: i32,
    batch_id: i32,
    total: usize,
    started: Instant,
    parts: BTreeMap<usize, StoredPart>,
}
impl PendingMigration {
    pub(super) fn expired(&self) -> bool {
        self.started.elapsed() >= SESSION_TTL
    }
    pub(super) fn progress(&self, now: u64) -> MigrationProgress {
        MigrationProgress {
            received: self.parts.len(),
            total: self.total,
            missing: (0..self.total)
                .filter(|i| !self.parts.contains_key(i))
                .map(|i| i + 1)
                .collect(),
            expires_at: now
                + SESSION_TTL
                    .saturating_sub(self.started.elapsed())
                    .as_millis() as u64,
        }
    }
}

pub(super) fn parse(uri: &str) -> AppResult<ParsedImport> {
    if !uri.trim().starts_with("otpauth-migration:") {
        return parse_uri(uri).map(ParsedImport::Standard);
    }
    if uri.len() > 65536 {
        return Err("Google 迁移链接过长".into());
    }
    let url = tauri::Url::parse(uri.trim()).map_err(|_| "Google 迁移链接格式无效")?;
    if url.scheme() != "otpauth-migration"
        || url.host_str() != Some("offline")
        || !matches!(url.path(), "" | "/")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.fragment().is_some()
    {
        return Err("仅支持 otpauth-migration://offline?data=… 迁移链接".into());
    }
    let mut data: Option<Zeroizing<String>> = None;
    // Do not use form decoding: an unescaped '+' belongs to standard Base64.
    for part in url.query().unwrap_or_default().split('&') {
        let (key, value) = part.split_once('=').unwrap_or((part, ""));
        if percent_encoding::percent_decode_str(key)
            .decode_utf8()
            .map_err(|_| "迁移参数编码无效")?
            == "data"
        {
            if data.is_some() {
                return Err("迁移链接包含重复 data 参数".into());
            }
            data = Some(Zeroizing::new(
                percent_encoding::percent_decode_str(value)
                    .decode_utf8()
                    .map_err(|_| "迁移数据编码无效")?
                    .into_owned(),
            ));
        }
    }
    let data = data.ok_or("Google 迁移链接缺少 data 参数")?;
    let bytes = Zeroizing::new(
        STANDARD
            .decode(data.as_bytes())
            .or_else(|_| STANDARD_NO_PAD.decode(data.as_bytes()))
            .or_else(|_| URL_SAFE.decode(data.as_bytes()))
            .or_else(|_| URL_SAFE_NO_PAD.decode(data.as_bytes()))
            .map_err(|_| "Google 迁移数据不是有效的 Base64，请检查链接是否完整")?,
    );
    if bytes.len() > 32768 {
        return Err("Google 迁移数据过大，请分组导出账号".into());
    }
    let payload = Payload::decode(bytes.as_slice())
        .map_err(|_| "Google 迁移数据损坏或不完整（Protobuf 无效）")?;
    // Version 2 exports use the same account fields and enum values as version 1.
    // Keep validating each account below; never infer algorithm/type from the version.
    if !matches!(payload.version, 0..=2) {
        return Err(format!(
            "暂不支持 Google 迁移二维码版本 {}（当前支持 0、1、2）；本次未导入任何账号",
            payload.version
        ));
    }
    let total = if payload.batch_size == 0 {
        1
    } else {
        usize::try_from(payload.batch_size).map_err(|_| "迁移总页数无效")?
    };
    let index = usize::try_from(payload.batch_index).map_err(|_| "迁移页码无效")?;
    if total > MAX_PARTS || index >= total {
        return Err("迁移页码无效（最多支持 100 张二维码）".into());
    }
    if payload.accounts.is_empty() || payload.accounts.len() > MAX_ACCOUNTS {
        return Err("迁移二维码中没有账号或账号数量超出限制".into());
    }
    let mut accounts = Vec::with_capacity(payload.accounts.len());
    for (index, parameter) in payload.accounts.iter().enumerate() {
        if parameter.otp_type != 2 {
            return Err(format!(
                "第 {} 个迁移账号使用 {}，当前仅支持 TOTP；本次未导入任何账号",
                index + 1,
                if parameter.otp_type == 1 {
                    "HOTP"
                } else {
                    "未知验证码类型"
                }
            ));
        }
        let algorithm = match parameter.algorithm {
            0 | 1 => "SHA1",
            2 => "SHA256",
            3 => "SHA512",
            _ => {
                return Err(format!(
                    "第 {} 个迁移账号的算法不受支持；本次未导入任何账号",
                    index + 1
                ))
            }
        };
        let digits = match parameter.digits {
            0 | 1 => 6,
            2 => 8,
            _ => return Err("迁移账号的验证码位数不受支持".into()),
        };
        let name = parameter.name.trim();
        let issuer = parameter.issuer.trim();
        let (label_issuer, label_account) = name
            .split_once(':')
            .map(|(a, b)| (a.trim(), b.trim()))
            .unwrap_or(("", name));
        // Only strip a prefix when it actually names this issuer; a colon may be part of an account.
        let account = if issuer.is_empty() || issuer == label_issuer {
            label_account
        } else {
            name
        };
        let issuer = if issuer.is_empty() {
            label_issuer
        } else {
            issuer
        };
        accounts.push(
            manual(&AccountInput {
                issuer: issuer.into(),
                account: account.into(),
                secret: BASE32_NOPAD.encode(&parameter.secret),
                algorithm: algorithm.into(),
                digits,
                period: 30,
            })
            .map_err(|message| {
                format!(
                    "第 {} 个迁移账号无效：{message}；本次未导入任何账号",
                    index + 1
                )
            })?,
        );
    }
    Ok(ParsedImport::Google(GooglePart {
        version: payload.version,
        batch_id: payload.batch_id,
        total,
        index,
        fingerprint: Sha256::digest(bytes.as_slice()).into(),
        accounts,
    }))
}

/// Stage all codes from one image transactionally. The caller commits the staged
/// session only after saving the complete account set to the encrypted vault.
pub(super) fn stage(
    pending: &mut Option<PendingMigration>,
    imports: Vec<ParsedImport>,
) -> AppResult<Vec<Account>> {
    let mut complete = Vec::new();
    for import in imports {
        match import {
            ParsedImport::Standard(account) => complete.push(account),
            ParsedImport::Google(part) => {
                if let Some(session) = pending.as_ref() {
                    if session.batch_id != part.batch_id
                        || session.total != part.total
                        || session.version != part.version
                    {
                        return Err("这张二维码不属于当前 Google 导出批次，请继续导入同一批次，或先清空迁移进度".into());
                    }
                }
                if part.total == 1 {
                    complete.extend(part.accounts);
                    if complete.len() > MAX_ACCOUNTS {
                        return Err("一次最多导入 1000 个账号".into());
                    }
                    continue;
                }
                let session = pending.get_or_insert_with(|| PendingMigration {
                    version: part.version,
                    batch_id: part.batch_id,
                    total: part.total,
                    started: Instant::now(),
                    parts: BTreeMap::new(),
                });
                if let Some(previous) = session.parts.get(&part.index) {
                    if previous.fingerprint != part.fingerprint {
                        return Err("相同页码的二维码内容不一致，请清空进度后重新导入".into());
                    }
                } else {
                    session.parts.insert(
                        part.index,
                        StoredPart {
                            fingerprint: part.fingerprint,
                            accounts: part.accounts,
                        },
                    );
                }
                let count: usize = session.parts.values().map(|part| part.accounts.len()).sum();
                if count > MAX_ACCOUNTS {
                    return Err("一次迁移最多支持 1000 个账号".into());
                }
                if session.parts.len() == session.total {
                    let session = pending.take().ok_or("无法读取迁移进度")?;
                    for part in session.parts.into_values() {
                        complete.extend(part.accounts);
                    }
                }
            }
        }
        if complete.len() > MAX_ACCOUNTS {
            return Err("一次最多导入 1000 个账号".into());
        }
    }
    Ok(complete)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authenticator::AuthenticatorStore;
    use image::DynamicImage;

    fn parameter(index: u8) -> Parameters {
        Parameters {
            secret: vec![index; 20],
            name: format!("Example:user-{index}"),
            issuer: "Example".into(),
            algorithm: 1,
            digits: 1,
            otp_type: 2,
            counter: 0,
        }
    }
    fn payload(index: u8, part: i32, total: i32, batch_id: i32) -> Payload {
        Payload {
            accounts: vec![parameter(index)],
            version: 1,
            batch_size: total,
            batch_index: part,
            batch_id,
        }
    }
    fn uri(payload: &Payload) -> String {
        format!(
            "otpauth-migration://offline?data={}",
            percent_encoding::utf8_percent_encode(
                &STANDARD.encode(payload.encode_to_vec()),
                percent_encoding::NON_ALPHANUMERIC
            )
        )
    }
    fn store(path: &std::path::Path) -> AuthenticatorStore {
        let mut store = AuthenticatorStore::new(path.into());
        store.key = Some(Zeroizing::new(vec![42; 32]));
        store
    }
    fn qr(uri: &str) -> image::GrayImage {
        let qr = qrcode::QrCode::new(uri.as_bytes()).unwrap();
        let width = qr.width() as u32;
        image::GrayImage::from_fn((width + 8) * 5, (width + 8) * 5, |x, y| {
            let (x, y) = (x / 5, y / 5);
            let dark = x >= 4
                && y >= 4
                && x < width + 4
                && y < width + 4
                && qr[((x - 4) as usize, (y - 4) as usize)] == qrcode::Color::Dark;
            image::Luma([if dark { 0 } else { 255 }])
        })
    }
    #[test]
    #[ignore = "requires an explicitly supplied local image; never stores or prints credentials"]
    fn local_migration_qr_compatibility() {
        let path = std::env::var_os("WORKTOOL_MIGRATION_TEST_IMAGE")
            .expect("set WORKTOOL_MIGRATION_TEST_IMAGE to a local QR image");
        let image = image::open(path).expect("cannot open local QR image");
        let mut prepared = rqrr::PreparedImage::prepare(image.to_luma8());
        let mut checked = 0;
        for grid in prepared.detect_grids() {
            let Ok((_, content)) = grid.decode() else {
                continue;
            };
            let content = Zeroizing::new(content);
            if !content.starts_with("otpauth-migration:") {
                continue;
            }
            let url = tauri::Url::parse(&content).expect("invalid migration URL");
            let data = url
                .query()
                .unwrap_or_default()
                .split('&')
                .find_map(|part| {
                    part.strip_prefix("data=").map(|value| {
                        Zeroizing::new(
                            percent_encoding::percent_decode_str(value).collect::<Vec<u8>>(),
                        )
                    })
                })
                .expect("missing migration data");
            let bytes = Zeroizing::new(STANDARD.decode(&data).expect("invalid migration Base64"));
            let payload = Payload::decode(bytes.as_slice()).expect("invalid migration protobuf");
            eprintln!(
                "Local QR metadata: version={}, pages={}, page_index={}, accounts={}",
                payload.version,
                payload.batch_size,
                payload.batch_index,
                payload.accounts.len()
            );
            for (index, parameter) in payload.accounts.iter().enumerate() {
                eprintln!(
                    "Account {} format: secret_bytes={}, algorithm={}, digits={}, type={}",
                    index + 1,
                    parameter.secret.len(),
                    parameter.algorithm,
                    parameter.digits,
                    parameter.otp_type
                );
            }
            let parsed = match parse(&content) {
                Ok(ParsedImport::Google(part)) => part,
                Ok(_) => panic!("expected Google migration"),
                Err(error) => panic!("local migration import failed: {error}"),
            };
            assert_eq!(parsed.accounts.len(), payload.accounts.len());
            for (account, parameter) in parsed.accounts.iter().zip(&payload.accounts) {
                let secret =
                    Zeroizing::new(BASE32_NOPAD.decode(account.secret.as_bytes()).unwrap());
                assert!(
                    secret.as_slice() == parameter.secret.as_slice(),
                    "secret bytes changed"
                );
                assert!(
                    super::super::code_at(account, 59).is_ok(),
                    "TOTP generation failed"
                );
            }
            checked += 1;
        }
        assert!(checked > 0, "no migration QR decoded");
    }
    #[test]
    fn independent_published_migration_fixture_decodes_legacy_defaults() {
        // Public, synthetic example from https://github.com/dim13/otpauth/blob/master/README.md
        // Not generated by our protobuf encoder: catches field-number and enum mismatches.
        let link = "otpauth-migration://offline?data=CjEKCkhlbGxvId6tvu8SGEV4YW1wbGU6YWxpY2VAZ29vZ2xlLmNvbRoHRXhhbXBsZTAC";
        let dir = tempfile::tempdir().unwrap();
        let mut vault = store(dir.path());
        assert_eq!(vault.import_uri(link).unwrap().added, 1);
        let saved = vault.load().unwrap();
        let account = &saved.accounts[0];
        assert_eq!(
            (
                &*account.issuer,
                &*account.account,
                &*account.algorithm,
                account.digits,
                account.period
            ),
            ("Example", "alice@google.com", "SHA1", 6, 30)
        );
        assert_eq!(
            BASE32_NOPAD.decode(account.secret.as_bytes()).unwrap(),
            b"Hello!\xde\xad\xbe\xef"
        );
    }
    #[test]
    fn migration_versions_preserve_secret_and_rfc_totp_results() {
        // Public RFC 6238 Appendix B vectors, checked after QR decoding and vault import.
        let vectors = [
            (1, "12345678901234567890", "SHA1", "94287082"),
            (2, "12345678901234567890123456789012", "SHA256", "46119246"),
            (
                3,
                "1234567890123456789012345678901234567890123456789012345678901234",
                "SHA512",
                "90693936",
            ),
        ];
        for version in [0, 1, 2] {
            let mut p = payload(1, 0, 1, 500);
            p.version = version;
            p.accounts = vectors
                .iter()
                .enumerate()
                .map(|(index, (algorithm, secret, _, _))| {
                    let mut parameter = parameter(index as u8 + 1);
                    parameter.secret = secret.as_bytes().to_vec();
                    parameter.algorithm = *algorithm;
                    parameter.digits = 2;
                    parameter
                })
                .collect();
            let dir = tempfile::tempdir().unwrap();
            let mut vault = store(dir.path());
            let report = vault
                .import_image(DynamicImage::ImageLuma8(qr(&uri(&p))))
                .unwrap();
            assert_eq!(report.added, 3);
            assert!(report.migration.is_none());
            let saved = vault.load().unwrap();
            for (account, (_, secret, algorithm, expected)) in saved.accounts.iter().zip(&vectors) {
                assert_eq!(
                    BASE32_NOPAD.decode(account.secret.as_bytes()).unwrap(),
                    secret.as_bytes()
                );
                assert_eq!(account.algorithm, *algorithm);
                assert_eq!((account.digits, account.period), (8, 30));
                assert_eq!(super::super::code_at(account, 59).unwrap(), *expected);
            }
        }
    }
    #[test]
    fn version_two_multipart_waits_for_every_page_and_rejects_mixed_versions() {
        let mut first = payload(1, 0, 2, 500);
        first.version = 2;
        let mut second = payload(2, 1, 2, 500);
        second.version = 2;
        let dir = tempfile::tempdir().unwrap();
        let mut vault = store(dir.path());
        assert_eq!(
            vault
                .import_uri(&uri(&second))
                .unwrap()
                .migration
                .unwrap()
                .missing,
            vec![1]
        );
        let mut legacy = payload(3, 0, 2, 500);
        legacy.version = 1;
        assert!(vault.import_uri(&uri(&legacy)).is_err());
        assert_eq!(vault.snapshot().unwrap().migration.unwrap().received, 1);
        assert!(!vault.path.exists());
        assert_eq!(vault.import_uri(&uri(&first)).unwrap().added, 2);
        assert!(vault.snapshot().unwrap().migration.is_none());
    }
    #[test]
    fn unsupported_versions_report_number_without_credentials_or_partial_imports() {
        for version in [-1, 3, i32::MAX] {
            let mut p = payload(1, 0, 1, 500);
            p.version = version;
            let dir = tempfile::tempdir().unwrap();
            let mut vault = store(dir.path());
            let error = match vault.import_uri(&uri(&p)) {
                Ok(_) => panic!("unsupported version was accepted"),
                Err(error) => error,
            };
            assert!(error.contains(&version.to_string()));
            assert!(!error.contains("user-1"));
            assert!(!error.contains(&BASE32_NOPAD.encode(&p.accounts[0].secret)));
            assert!(!vault.path.exists());
            assert!(vault.pending_migration.is_none());
        }
    }
    #[test]
    fn single_qr_imports_multiple_accounts_preserves_algorithms_and_deduplicates() {
        let mut payload = payload(1, 0, 1, -12345);
        let mut second = parameter(2);
        second.algorithm = 2;
        second.digits = 2;
        let mut third = parameter(3);
        third.algorithm = 3;
        third.issuer = "".into();
        payload.accounts.extend([second, third]);
        let dir = tempfile::tempdir().unwrap();
        let mut vault = store(dir.path());
        assert_eq!(
            vault
                .import_image(DynamicImage::ImageLuma8(qr(&uri(&payload))))
                .unwrap()
                .added,
            3
        );
        let saved = vault.load().unwrap();
        assert_eq!(
            (&*saved.accounts[1].algorithm, saved.accounts[1].digits),
            ("SHA256", 8)
        );
        assert_eq!(
            (&*saved.accounts[2].issuer, &*saved.accounts[2].algorithm),
            ("Example", "SHA512")
        );
        assert_eq!(vault.import_uri(&uri(&payload)).unwrap().duplicates, 3);
        let disk = std::fs::read_to_string(&vault.path).unwrap();
        assert!(!disk.contains("user-1"));
        assert!(!disk.contains(&saved.accounts[0].secret));
    }
    #[test]
    fn multipart_out_of_order_waits_for_all_pages_and_does_not_expose_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = store(dir.path());
        let first = uri(&payload(1, 0, 2, 555));
        let second = uri(&payload(2, 1, 2, 555));
        let progress = vault.import_uri(&second).unwrap().migration.unwrap();
        assert_eq!(
            (progress.received, progress.total, progress.missing),
            (1, 2, vec![1])
        );
        assert!(!vault.path.exists());
        assert!(vault.snapshot().unwrap().accounts.is_empty());
        let public = serde_json::to_string(&vault.snapshot().unwrap()).unwrap();
        assert!(!public.contains("secret"));
        assert!(!public.contains("user-2"));
        assert_eq!(
            vault
                .import_uri(&second)
                .unwrap()
                .migration
                .unwrap()
                .received,
            1
        );
        let report = vault.import_uri(&first).unwrap();
        assert_eq!(report.added, 2);
        assert!(report.migration.is_none());
        assert_eq!(vault.snapshot().unwrap().accounts.len(), 2);
        vault.import_uri(&first).unwrap();
        assert_eq!(vault.import_uri(&second).unwrap().duplicates, 2);
    }
    #[test]
    fn conflicting_batches_and_pages_do_not_change_pending_or_vault() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = store(dir.path());
        vault.import_uri(&uri(&payload(1, 0, 2, 100))).unwrap();
        for invalid in [
            payload(2, 1, 2, 200),
            payload(2, 0, 2, 100),
            payload(2, 1, 3, 100),
        ] {
            assert!(vault.import_uri(&uri(&invalid)).is_err());
            assert_eq!(vault.snapshot().unwrap().migration.unwrap().received, 1);
            assert!(!vault.path.exists());
        }
        // A failed atomic vault save must keep the previously received page for retry.
        std::fs::write(&vault.path, b"damaged").unwrap();
        assert!(vault.import_uri(&uri(&payload(2, 1, 2, 100))).is_err());
        assert_eq!(vault.pending_migration.as_ref().unwrap().parts.len(), 1);
        std::fs::remove_file(&vault.path).unwrap();
        assert_eq!(
            vault
                .import_uri(&uri(&payload(2, 1, 2, 100)))
                .unwrap()
                .added,
            2
        );
    }
    #[test]
    fn incomplete_migration_can_be_cancelled_and_expires_without_writing() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = store(dir.path());
        let link = uri(&payload(1, 0, 2, 12));
        vault.import_uri(&link).unwrap();
        vault.cancel_migration();
        assert!(vault.snapshot().unwrap().migration.is_none());
        vault.import_uri(&link).unwrap();
        vault.pending_migration.as_mut().unwrap().started =
            Instant::now() - Duration::from_secs(601);
        assert!(vault.snapshot().unwrap().migration.is_none());
        assert!(!vault.path.exists());
        vault.import_uri(&link).unwrap();
        assert!(AuthenticatorStore::new(dir.path().into())
            .snapshot()
            .unwrap()
            .migration
            .is_none());
    }
    #[test]
    fn rejects_corruption_unsupported_types_and_invalid_metadata_without_partial_imports() {
        let mut invalid = Vec::new();
        for version in [0, 1, 2] {
            for change in 0..10 {
                let mut p = payload(1, 0, 1, 0);
                p.version = version;
                match change {
                    0 => p.accounts[0].otp_type = 1,
                    1 => p.accounts[0].otp_type = 0,
                    2 => p.accounts[0].algorithm = 4,
                    3 => p.accounts[0].digits = 3,
                    4 => p.accounts[0].secret = vec![1; 4],
                    5 => p.version = 3,
                    6 => p.batch_index = 1,
                    7 => p.batch_size = -1,
                    8 => p.batch_size = 101,
                    _ => p.accounts.clear(),
                }
                // Preceding valid accounts must never be imported when a later one is unsupported.
                if change < 5 {
                    p.accounts.insert(0, parameter(2));
                }
                invalid.push(uri(&p));
            }
        }
        invalid.extend([
            "otpauth-migration://offline?data=%%%%".into(),
            "otpauth-migration://offline?data=AA==".into(),
            "otpauth-migration://offline?data=".into(),
            "otpauth-migration://offline?data=AA&data=BB".into(),
            "otpauth-migration://online?data=AA".into(),
        ]);
        let dir = tempfile::tempdir().unwrap();
        let mut vault = store(dir.path());
        for link in invalid {
            assert!(vault.import_uri(&link).is_err());
            assert!(!vault.path.exists());
            assert!(vault.pending_migration.is_none());
        }
    }
    #[test]
    fn supports_percent_encoded_and_raw_standard_and_url_safe_base64() {
        let payload = payload(251, 0, 1, 100);
        let bytes = payload.encode_to_vec();
        assert!(STANDARD.encode(&bytes).contains('+'));
        let dir = tempfile::tempdir().unwrap();
        let mut vault = store(dir.path());
        for engine in [STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD] {
            let link = format!("otpauth-migration://offline?data={}", engine.encode(&bytes));
            vault.import_uri(&link).unwrap();
        }
        assert_eq!(vault.snapshot().unwrap().accounts.len(), 1);
    }
    #[test]
    fn two_migration_qr_codes_in_one_screenshot_complete_together() {
        let first = qr(&uri(&payload(1, 0, 2, 22)));
        let second = qr(&uri(&payload(2, 1, 2, 22)));
        let mut combined = image::GrayImage::from_pixel(
            first.width() + second.width() + 40,
            first.height().max(second.height()),
            image::Luma([255]),
        );
        image::imageops::overlay(&mut combined, &first, 0, 0);
        image::imageops::overlay(&mut combined, &second, first.width() as i64 + 40, 0);
        let dir = tempfile::tempdir().unwrap();
        let mut vault = store(dir.path());
        let result = vault
            .import_image(DynamicImage::ImageLuma8(combined))
            .unwrap();
        assert_eq!(result.added, 2);
        assert!(result.migration.is_none());
    }
}
