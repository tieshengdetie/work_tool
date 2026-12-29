use crate::models::AppResult;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{Cursor, Read},
    path::Path,
};
use zip::ZipArchive;

const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];
const UNIT_SEP: char = '\x1f';

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldPreview {
    pub index: usize,
    pub name: String,
    pub sample: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldMapping {
    pub word: usize,
    pub phonetic: Option<usize>,
    pub meaning: Option<usize>,
    pub audio: Option<usize>,
    pub example_en: Option<usize>,
    pub example_zh: Option<usize>,
    #[serde(default)]
    pub rubric: Option<usize>,
    #[serde(default)]
    pub choices: Option<usize>,
    #[serde(default)]
    pub unit: Option<usize>,
    #[serde(default)]
    pub category: Option<usize>,
    #[serde(default)]
    pub image: Option<usize>,
    #[serde(default)]
    pub audio_text: Option<usize>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisSection {
    pub label: String,
    pub html: String,
    #[serde(default)]
    pub text: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardMeta {
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub rubric: String,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub answer: String,
    #[serde(default)]
    pub suffix: String,
    #[serde(default)]
    pub choices: Vec<String>,
    #[serde(default)]
    pub image_file: Option<String>,
    #[serde(default)]
    pub audio_text: String,
    #[serde(default)]
    pub analysis: String,
    #[serde(default)]
    pub badges: Vec<String>,
    #[serde(default)]
    pub tip: String,
    #[serde(default)]
    pub sections: Vec<AnalysisSection>,
}

fn default_deck_type() -> String {
    "vocab".into()
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApkgInspection {
    pub path: String,
    pub file_name: String,
    pub suggested_deck_name: String,
    pub deck_type: String,
    pub total_notes: usize,
    pub audio_count: usize,
    pub fields: Vec<FieldPreview>,
    pub suggested_mapping: FieldMapping,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportApkgInput {
    pub path: String,
    pub deck_name: String,
    #[serde(default = "default_deck_type")]
    pub deck_type: String,
    pub daily_goal: u32,
    pub order: String,
    pub mapping: FieldMapping,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordDef {
    pub pos: String,
    pub cls: String,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordExample {
    pub en: String,
    pub zh: String,
}

#[derive(Clone, Debug)]
pub struct ParsedWord {
    pub word: String,
    pub phonetic: String,
    pub defs: Vec<WordDef>,
    pub examples: Vec<WordExample>,
    pub audio_file: Option<String>,
    pub meta: CardMeta,
}

fn maybe_decompress_zstd(bytes: &[u8]) -> AppResult<Vec<u8>> {
    if bytes.starts_with(&ZSTD_MAGIC) {
        let mut decoder = ruzstd::StreamingDecoder::new(Cursor::new(bytes))
            .map_err(|e| format!("Zstd 解压初始化失败：{e}"))?;
        let mut out = Vec::new();
        decoder
            .read_to_end(&mut out)
            .map_err(|e| format!("Zstd 解压失败：{e}"))?;
        Ok(out)
    } else {
        Ok(bytes.to_vec())
    }
}

fn read_zip_entry(archive: &mut ZipArchive<File>, name: &str, max_bytes: usize) -> AppResult<Option<Vec<u8>>> {
    let Ok(file) = archive.by_name(name) else {
        return Ok(None);
    };
    let mut out = Vec::new();
    file.take(max_bytes as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|e| format!("读取组卡包条目 {name} 失败：{e}"))?;
    if out.len() > max_bytes {
        return Err(format!("组卡包条目 {name} 超过大小限制"));
    }
    Ok(Some(out))
}

/// 解析 Anki media 索引（兼容 JSON 与 Zstd+Protobuf MediaEntries）
/// 返回：真实媒体文件名 -> ZIP 内数字条目名（如 "youdao-xxx.mp3" -> "344"）
pub fn parse_media_map(raw: &[u8]) -> AppResult<HashMap<String, String>> {
    if raw.is_empty() {
        return Ok(HashMap::new());
    }
    let decoded = maybe_decompress_zstd(raw)?;
    let trimmed = decoded
        .iter()
        .copied()
        .skip_while(|b| b.is_ascii_whitespace())
        .next();

    let mut filename_to_zip = HashMap::new();
    if trimmed == Some(b'{') {
        let map: HashMap<String, String> =
            serde_json::from_slice(&decoded).map_err(|e| format!("解析 media JSON 失败：{e}"))?;
        for (zip_idx, real_name) in map {
            if let Some(clean) = sanitize_media_filename(&real_name) {
                filename_to_zip.insert(clean, zip_idx);
            }
        }
    } else {
        for (idx, entry) in decode_protobuf_media_entries(&decoded)?.into_iter().enumerate() {
            let zip_key = entry
                .legacy_zip_filename
                .map(|n| n.to_string())
                .unwrap_or_else(|| idx.to_string());
            if let Some(clean) = sanitize_media_filename(&entry.name) {
                filename_to_zip.insert(clean, zip_key);
            }
        }
    }
    Ok(filename_to_zip)
}

#[derive(Default)]
struct ProtoMediaEntry {
    name: String,
    legacy_zip_filename: Option<u32>,
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut result = 0u64;
    let mut shift = 0;
    while *pos < buf.len() && shift < 64 {
        let b = buf[*pos];
        *pos += 1;
        result |= ((b & 0x7F) as u64) << shift;
        if b & 0x80 == 0 {
            return Some(result);
        }
        shift += 7;
    }
    None
}

fn skip_wire_value(buf: &[u8], pos: &mut usize, wire_type: u64) -> Option<()> {
    match wire_type {
        0 => {
            read_varint(buf, pos)?;
            Some(())
        }
        1 => {
            *pos = pos.checked_add(8)?;
            (*pos <= buf.len()).then_some(())
        }
        2 => {
            let len = read_varint(buf, pos)? as usize;
            *pos = pos.checked_add(len)?;
            (*pos <= buf.len()).then_some(())
        }
        5 => {
            *pos = pos.checked_add(4)?;
            (*pos <= buf.len()).then_some(())
        }
        _ => None,
    }
}

fn decode_protobuf_media_entries(buf: &[u8]) -> AppResult<Vec<ProtoMediaEntry>> {
    let mut entries = Vec::new();
    let mut pos = 0;
    while pos < buf.len() {
        let tag = read_varint(buf, &mut pos).ok_or("解析 Protobuf media 标签失败")?;
        let field_num = tag >> 3;
        let wire_type = tag & 0x07;
        if field_num == 1 && wire_type == 2 {
            let len = read_varint(buf, &mut pos).ok_or("解析 MediaEntry 长度失败")? as usize;
            let end = pos.checked_add(len).filter(|&e| e <= buf.len()).ok_or("MediaEntry 越界")?;
            let sub = &buf[pos..end];
            pos = end;
            let mut sub_pos = 0;
            let mut item = ProtoMediaEntry::default();
            while sub_pos < sub.len() {
                let st = read_varint(sub, &mut sub_pos).ok_or("解析 MediaEntry 子字段失败")?;
                let s_field = st >> 3;
                let s_wire = st & 0x07;
                match (s_field, s_wire) {
                    (1, 2) => {
                        let slen = read_varint(sub, &mut sub_pos).ok_or("name 长度无效")? as usize;
                        let send = sub_pos.checked_add(slen).filter(|&e| e <= sub.len()).ok_or("name 越界")?;
                        item.name = String::from_utf8_lossy(&sub[sub_pos..send]).into_owned();
                        sub_pos = send;
                    }
                    (255, 0) => {
                        item.legacy_zip_filename = Some(read_varint(sub, &mut sub_pos).ok_or("zip 序号无效")? as u32);
                    }
                    _ => {
                        skip_wire_value(sub, &mut sub_pos, s_wire).ok_or("跳过未知 Protobuf 字段失败")?;
                    }
                }
            }
            entries.push(item);
        } else {
            skip_wire_value(buf, &mut pos, wire_type).ok_or("跳过顶层 Protobuf 字段失败")?;
        }
    }
    Ok(entries)
}

pub fn sanitize_media_filename(name: &str) -> Option<String> {
    let base = name.trim().rsplit(['/', '\\']).next()?.trim();
    if base.is_empty() || base == "." || base == ".." || base.len() > 200 {
        return None;
    }
    let clean: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    Some(clean)
}

fn open_anki_sqlite(archive: &mut ZipArchive<File>) -> AppResult<(tempfile::NamedTempFile, Connection)> {
    // 严格按优先级探测：collection.anki21b > collection.anki21 > collection.anki2
    let db_bytes = if let Some(raw) = read_zip_entry(archive, "collection.anki21b", 256 * 1024 * 1024)? {
        maybe_decompress_zstd(&raw)?
    } else if let Some(raw) = read_zip_entry(archive, "collection.anki21", 256 * 1024 * 1024)? {
        raw
    } else if let Some(raw) = read_zip_entry(archive, "collection.anki2", 256 * 1024 * 1024)? {
        raw
    } else {
        return Err("未在 .apkg 中找到 Anki 数据库（collection.anki21b / anki21 / anki2）".into());
    };

    let temp = tempfile::NamedTempFile::new().map_err(|e| format!("创建临时数据库失败：{e}"))?;
    fs::write(temp.path(), &db_bytes).map_err(|e| format!("写入临时数据库失败：{e}"))?;

    let conn = Connection::open_with_flags(temp.path(), OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("打开 Anki SQLite 数据库失败：{e}"))?;

    // 注册 Anki Schema 18 所需的自定义 unicase 排序规则
    conn.create_collation("unicase", |a, b| a.to_lowercase().cmp(&b.to_lowercase()))
        .map_err(|e| format!("注册 unicase 排序规则失败：{e}"))?;

    Ok((temp, conn))
}

fn table_exists(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
        [name],
        |r| r.get::<_, i64>(0),
    )
    .unwrap_or(0)
        > 0
}

fn read_deck_name(conn: &Connection, fallback: &str) -> String {
    let mut names = Vec::new();
    if table_exists(conn, "decks") {
        if let Ok(mut stmt) = conn.prepare("SELECT name FROM decks") {
            if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                for name in rows.flatten() {
                    let normalized = name.replace(UNIT_SEP, " / ").replace("::", " / ");
                    names.push(normalized);
                }
            }
        }
    } else if let Ok(decks_json) = conn.query_row("SELECT decks FROM col LIMIT 1", [], |r| r.get::<_, String>(0)) {
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&decks_json) {
            for val in map.values() {
                if let Some(name) = val.get("name").and_then(Value::as_str) {
                    names.push(name.replace("::", " / "));
                }
            }
        }
    }
    names
        .into_iter()
        .find(|n| !n.trim().is_empty() && !n.eq_ignore_ascii_case("Default") && n != "默认")
        .unwrap_or_else(|| fallback.to_owned())
}

/// 读取主模板（笔记数最多的 mid）对应的字段名列表与该模板下的原始笔记行
fn read_primary_notetype_and_notes(conn: &Connection) -> AppResult<(Vec<String>, Vec<Vec<String>>)> {
    let primary_mid: i64 = conn
        .query_row(
            "SELECT mid FROM notes GROUP BY mid ORDER BY COUNT(*) DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .map_err(|_| "该 .apkg 组卡包中没有可导入的卡片记录")?;

    let mut field_names = Vec::new();
    if table_exists(conn, "fields") {
        if let Ok(mut stmt) = conn.prepare("SELECT name FROM fields WHERE ntid = ?1 ORDER BY ord ASC") {
            if let Ok(rows) = stmt.query_map([primary_mid], |r| r.get::<_, String>(0)) {
                field_names.extend(rows.flatten());
            }
        }
    }
    if field_names.is_empty() && table_exists(conn, "col") {
        if let Ok(models_raw) = conn.query_row("SELECT models FROM col LIMIT 1", [], |r| r.get::<_, String>(0)) {
            if let Ok(Value::Object(models)) = serde_json::from_str::<Value>(&models_raw) {
                let key = primary_mid.to_string();
                if let Some(model) = models.get(&key).or_else(|| models.values().next()) {
                    if let Some(flds) = model.get("flds").and_then(Value::as_array) {
                        for f in flds {
                            if let Some(n) = f.get("name").and_then(Value::as_str) {
                                field_names.push(n.to_owned());
                            }
                        }
                    }
                }
            }
        }
    }

    let mut stmt = conn
        .prepare("SELECT flds FROM notes WHERE mid = ?1 ORDER BY id ASC")
        .map_err(|e| format!("读取笔记列表失败：{e}"))?;
    let rows = stmt
        .query_map([primary_mid], |r| r.get::<_, String>(0))
        .map_err(|e| format!("查询笔记失败：{e}"))?;

    let mut notes = Vec::new();
    let mut max_cols = field_names.len();
    for flds in rows.flatten() {
        let cols: Vec<String> = flds.split(UNIT_SEP).map(|s| s.to_owned()).collect();
        max_cols = max_cols.max(cols.len());
        notes.push(cols);
    }
    while field_names.len() < max_cols {
        field_names.push(format!("字段 {}", field_names.len() + 1));
    }
    Ok((field_names, notes))
}

pub fn decode_html_entities(input: &str) -> String {
    input
        .replace("&nbsp;", " ")
        .replace("&#160;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

/// 将 HTML 转为保留换行的纯文本（移除 [sound:...] 与 style/script 块）
pub fn strip_html_preserve_lines(raw: &str) -> String {
    let without_sound = remove_sound_tags(raw);
    let mut out = String::with_capacity(without_sound.len());
    let mut in_tag = false;
    let mut tag_buf = String::new();
    let mut skip_block: Option<&'static str> = None;

    for ch in without_sound.chars() {
        if in_tag {
            if ch == '>' {
                in_tag = false;
                let lower = tag_buf.trim().to_ascii_lowercase();
                if let Some(end_tag) = skip_block {
                    if lower.starts_with(end_tag) {
                        skip_block = None;
                    }
                } else if lower.starts_with("style") {
                    skip_block = Some("/style");
                } else if lower.starts_with("script") {
                    skip_block = Some("/script");
                } else if lower.starts_with("br")
                    || lower.starts_with("/p")
                    || lower.starts_with("/div")
                    || lower.starts_with("/li")
                    || lower.starts_with("/tr")
                {
                    out.push('\n');
                }
                tag_buf.clear();
            } else {
                tag_buf.push(ch);
            }
        } else if ch == '<' {
            in_tag = true;
            tag_buf.clear();
        } else if skip_block.is_none() {
            out.push(ch);
        }
    }

    let decoded = decode_html_entities(&out);
    decoded
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn extract_safe_class_attr(attr_str: &str) -> Option<String> {
    let bytes = attr_str.as_bytes();
    let lower = attr_str.to_ascii_lowercase();
    let mut search_from = 0;
    while let Some(rel) = lower[search_from..].find("class") {
        let pos = search_from + rel;
        let prev_ok = pos == 0 || bytes[pos - 1].is_ascii_whitespace();
        let after_key = &attr_str[pos + 5..];
        let after_trim = after_key.trim_start();
        if prev_ok && after_trim.starts_with('=') {
            let val_part = after_trim[1..].trim_start();
            let raw_val = if let Some(rest) = val_part.strip_prefix('"') {
                rest.split('"').next().unwrap_or("")
            } else if let Some(rest) = val_part.strip_prefix('\'') {
                rest.split('\'').next().unwrap_or("")
            } else {
                val_part.split_whitespace().next().unwrap_or("")
            };
            let safe_classes: Vec<&str> = raw_val
                .split_whitespace()
                .filter(|c| {
                    !c.is_empty()
                        && c.len() <= 64
                        && c.chars()
                            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
                })
                .collect();
            if !safe_classes.is_empty() {
                return Some(safe_classes.join(" "));
            }
            return None;
        }
        search_from = pos + 5;
    }
    None
}

/// 保留安全语义 HTML 与 class（如 Kindle 意群下划线、着重号、斜体、楷体），移除 script/style/事件属性
pub fn sanitize_rich_html(raw: &str) -> String {
    let without_sound = remove_sound_tags(raw);
    let mut out = String::with_capacity(without_sound.len());
    let mut in_tag = false;
    let mut tag_buf = String::new();
    let mut skip_block: Option<&'static str> = None;

    for ch in without_sound.chars() {
        if in_tag {
            if ch == '>' {
                in_tag = false;
                let trimmed = tag_buf.trim();
                let lower = trimmed.to_ascii_lowercase();
                if let Some(end_tag) = skip_block {
                    if lower.starts_with(end_tag) {
                        skip_block = None;
                    }
                } else if lower.starts_with("script") {
                    skip_block = Some("/script");
                } else if lower.starts_with("style") {
                    skip_block = Some("/style");
                } else {
                    let is_closing = trimmed.starts_with('/');
                    let body = trimmed.trim_start_matches('/').trim_end_matches('/').trim();
                    let name_end = body
                        .find(|c: char| c.is_ascii_whitespace())
                        .unwrap_or(body.len());
                    let tag_name = body[..name_end].to_ascii_lowercase();
                    let attr_part = &body[name_end..];

                    let allowed = matches!(
                        tag_name.as_str(),
                        "span"
                            | "p"
                            | "div"
                            | "br"
                            | "b"
                            | "strong"
                            | "i"
                            | "em"
                            | "u"
                            | "sub"
                            | "sup"
                            | "mark"
                            | "ul"
                            | "ol"
                            | "li"
                            | "small"
                    );
                    if allowed {
                        if tag_name == "br" {
                            out.push_str("<br>");
                        } else if is_closing {
                            out.push_str(&format!("</{tag_name}>"));
                        } else if let Some(cls) = extract_safe_class_attr(attr_part) {
                            out.push_str(&format!("<{tag_name} class=\"{cls}\">"));
                        } else {
                            out.push_str(&format!("<{tag_name}>"));
                        }
                    }
                }
                tag_buf.clear();
            } else {
                tag_buf.push(ch);
            }
        } else if ch == '<' {
            in_tag = true;
            tag_buf.clear();
        } else if skip_block.is_none() {
            out.push(ch);
        }
    }

    out.trim().to_owned()
}

fn friendly_section_label(field_name: &str) -> String {
    match field_name.trim().to_ascii_lowercase().as_str() {
        "parts" => "意群训练".into(),
        "mark" => "标志".into(),
        "cn" | "zh" | "chinese" | "translation" => "译文".into(),
        "explain" | "explanation" | "analysis" => "解释".into(),
        "meaning" | "back" => "释义".into(),
        "notes" | "note" => "笔记".into(),
        "example" | "examples" => "例句".into(),
        _ => field_name.trim().to_owned(),
    }
}

fn is_tip_field(field_name: &str) -> bool {
    let lower = field_name.trim().to_ascii_lowercase();
    matches!(lower.as_str(), "tip" | "tips" | "hint" | "hints")
        || field_name.contains("提示")
}

fn is_badge_field(field_name: &str) -> Option<&'static str> {
    let lower = field_name.trim().to_ascii_lowercase();
    match lower.as_str() {
        "category" | "cat" => Some(""),
        "idx" | "id" | "no" | "num" | "number" => Some("#"),
        "type" | "kind" => Some(""),
        "score" | "difficulty" | "level" => Some("难度 "),
        "unit" => Some("Unit "),
        _ if field_name.contains("分类") || field_name.contains("类型") => Some(""),
        _ if field_name.contains("编号") || field_name.contains("序号") => Some("#"),
        _ if field_name.contains("难度") => Some("难度 "),
        _ => None,
    }
}

fn remove_sound_tags(raw: &str) -> String {
    let mut result = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find("[sound:") {
        result.push_str(&rest[..start]);
        let after = &rest[start + 7..];
        if let Some(end) = after.find(']') {
            rest = &after[end + 1..];
        } else {
            break;
        }
    }
    result.push_str(rest);
    result
}

pub fn extract_first_sound_tag(raw: &str) -> Option<String> {
    let start = raw.find("[sound:")?;
    let after = &raw[start + 7..];
    let end = after.find(']')?;
    sanitize_media_filename(&after[..end])
}

pub fn normalize_target_word(raw: &str) -> Option<String> {
    let text = strip_html_preserve_lines(raw);
    let first_line = text.lines().next()?.trim();
    // 折叠连续空格，仅保留可键盘跟打的英文字母、空格、连字符和撇号
    let collapsed = first_line.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() || collapsed.len() > 80 {
        return None;
    }
    let has_alpha = collapsed.chars().any(|c| c.is_ascii_alphabetic());
    let all_typable = collapsed
        .chars()
        .all(|c| c.is_ascii_alphabetic() || matches!(c, ' ' | '-' | '\''));
    (has_alpha && all_typable).then_some(collapsed)
}

fn pos_class(pos: &str) -> &'static str {
    let p = pos.trim_end_matches('.').to_ascii_lowercase();
    match p.as_str() {
        "v" | "vt" | "vi" | "verb" => "pos-v",
        "n" | "noun" | "pron" => "pos-n",
        "adj" | "a" | "adv" | "num" => "pos-adj",
        _ => "pos-phr",
    }
}

pub fn parse_definitions(raw: &str, is_phrase: bool) -> Vec<WordDef> {
    let lines = strip_html_preserve_lines(raw);
    let mut defs = Vec::new();
    let known_pos = [
        "vt.", "vi.", "v.", "adj.", "adv.", "n.", "prep.", "conj.", "pron.", "phr.", "num.", "int.", "a.",
    ];

    for line in lines.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if let Some(&matched) = known_pos.iter().find(|&&p| lower.starts_with(p)) {
            let rest = trimmed[matched.len()..].trim();
            let display_pos = if matched == "a." { "adj." } else { matched };
            defs.push(WordDef {
                pos: display_pos.to_owned(),
                cls: pos_class(display_pos).to_owned(),
                text: if rest.is_empty() { trimmed.to_owned() } else { rest.to_owned() },
            });
        } else {
            defs.push(WordDef {
                pos: if is_phrase { "phr." } else { "释义" }.to_owned(),
                cls: if is_phrase { "pos-phr" } else { "pos-n" }.to_owned(),
                text: trimmed.to_owned(),
            });
        }
        if defs.len() >= 3 {
            break;
        }
    }
    if defs.is_empty() {
        defs.push(WordDef {
            pos: if is_phrase { "phr." } else { "释义" }.to_owned(),
            cls: if is_phrase { "pos-phr" } else { "pos-n" }.to_owned(),
            text: "暂无释义".into(),
        });
    }
    defs
}

fn strip_leading_numbering(s: &str) -> &str {
    let t = s.trim();
    if let Some(rest) = t.strip_prefix('(') {
        if let Some(idx) = rest.find(')') {
            if idx <= 3 && rest[..idx].chars().all(|c| c.is_ascii_digit()) {
                return rest[idx + 1..].trim();
            }
        }
    }
    for sep in ['.','、'] {
        if let Some(idx) = t.find(sep) {
            if idx > 0 && idx <= 3 && t[..idx].chars().all(|c| c.is_ascii_digit()) {
                return t[idx + sep.len_utf8()..].trim();
            }
        }
    }
    t
}

pub fn pair_examples(en_raw: Option<&str>, zh_raw: Option<&str>) -> Vec<WordExample> {
    let en_lines: Vec<String> = en_raw
        .map(strip_html_preserve_lines)
        .unwrap_or_default()
        .lines()
        .map(|l| strip_leading_numbering(l).to_owned())
        .filter(|l| !l.is_empty())
        .collect();
    let zh_lines: Vec<String> = zh_raw
        .map(strip_html_preserve_lines)
        .unwrap_or_default()
        .lines()
        .map(|l| strip_leading_numbering(l).to_owned())
        .filter(|l| !l.is_empty())
        .collect();

    let mut out = Vec::new();
    for (i, en) in en_lines.into_iter().take(5).enumerate() {
        let zh = zh_lines.get(i).cloned().unwrap_or_default();
        out.push(WordExample { en, zh });
    }
    out
}

fn contains_cjk(s: &str) -> bool {
    s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}

/// 解析 Anki Cloze 语法 `{{c1::answer}}` 或 `{{c1::answer::hint}}`
pub fn parse_cloze_text(raw: &str) -> Option<(String, String, String)> {
    let cleaned = strip_html_preserve_lines(raw).replace('\n', " ");
    let start = cleaned.find("{{c")?;
    let after_c = &cleaned[start + 3..];
    let sep = after_c.find("::")?;
    if !after_c[..sep].chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let body = &after_c[sep + 2..];
    let end = body.find("}}")?;
    let inner = &body[..end];
    let answer = inner.split("::").next().unwrap_or(inner).trim();
    if answer.is_empty() {
        return None;
    }
    let prefix = cleaned[..start].trim().to_owned();
    let suffix_raw = &body[end + 2..];
    // 如果句尾还有其他 {{cN::x}}，展开为纯文本便于阅读
    let suffix = expand_remaining_clozes(suffix_raw).trim().to_owned();
    let norm_answer = answer.split_whitespace().collect::<Vec<_>>().join(" ");
    Some((prefix, norm_answer, suffix))
}

fn expand_remaining_clozes(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find("{{c") {
        out.push_str(&rest[..start]);
        let after_c = &rest[start + 3..];
        let Some(sep) = after_c.find("::") else {
            out.push_str("{{c");
            rest = after_c;
            continue;
        };
        if !after_c[..sep].chars().all(|c| c.is_ascii_digit()) {
            out.push_str("{{c");
            rest = after_c;
            continue;
        }
        let body = &after_c[sep + 2..];
        let Some(end) = body.find("}}") else {
            out.push_str(body);
            return out;
        };
        let ans = body[..end].split("::").next().unwrap_or(&body[..end]).trim();
        out.push_str(ans);
        rest = &body[end + 2..];
    }
    out.push_str(rest);
    out
}

pub fn extract_first_image_src(raw: &str) -> Option<String> {
    let lower = raw.to_ascii_lowercase();
    let img_idx = lower.find("<img")?;
    let tag = &raw[img_idx..];
    let tag_end = tag.find('>')?;
    let tag_slice = &tag[..tag_end];
    let tag_lower = tag_slice.to_ascii_lowercase();
    let src_idx = tag_lower.find("src=")?;
    let val = tag_slice[src_idx + 4..].trim_start();
    let extracted = if let Some(rest) = val.strip_prefix('"') {
        rest.split('"').next()?
    } else if let Some(rest) = val.strip_prefix('\'') {
        rest.split('\'').next()?
    } else {
        val.split_whitespace().next()?
    };
    sanitize_media_filename(extracted)
}

fn parse_choices(raw: &str) -> Vec<String> {
    strip_html_preserve_lines(raw)
        .split(['/', '\n', ';', '；'])
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .take(24)
        .collect()
}

fn detect_deck_type(field_names: &[String], notes: &[Vec<String>], target_idx: usize) -> String {
    let sample_slice = &notes[..notes.len().min(20)];
    let cloze_hits = sample_slice
        .iter()
        .filter(|r| {
            r.iter().any(|c| c.contains("{{c1::") || c.contains("{{c2::"))
        })
        .count();
    if cloze_hits > 0 {
        return "cloze".into();
    }
    let has_sentence_field = field_names.iter().any(|n| {
        let l = n.to_ascii_lowercase();
        n.contains("长难句") || n.contains("句子") || l == "sentence"
    });
    let long_hits = sample_slice
        .iter()
        .filter_map(|r| r.get(target_idx))
        .filter(|s| {
            let clean = strip_html_preserve_lines(s).replace('\n', " ");
            clean.chars().count() > 45
                || (clean.split_whitespace().count() >= 6 && clean.contains('.'))
        })
        .count();
    if has_sentence_field || long_hits * 2 >= sample_slice.len().max(1) {
        return "sentence".into();
    }
    "vocab".into()
}

fn auto_detect_mapping(field_names: &[String], sample_notes: &[Vec<String>]) -> FieldMapping {
    let mut word = None;
    let mut phonetic = None;
    let mut meaning = None;
    let mut audio = None;
    let mut example_en = None;
    let mut example_zh = None;
    let mut rubric = None;
    let mut choices = None;
    let mut unit = None;
    let mut category = None;
    let mut image = None;
    let mut audio_text = None;

    // 1. 先根据字段名称直观匹配
    for (idx, name) in field_names.iter().enumerate() {
        let lower = name.to_ascii_lowercase();
        if word.is_none()
            && (name.contains("单词")
                || name.contains("长难句")
                || lower == "word"
                || lower == "en"
                || lower == "english"
                || lower == "front"
                || lower == "question"
                || lower == "expression"
                || lower == "term"
                || lower == "text")
        {
            word = Some(idx);
        } else if phonetic.is_none()
            && (name.contains("音标") || lower.contains("phonetic") || lower.contains("ipa"))
        {
            phonetic = Some(idx);
        } else if meaning.is_none()
            && (name.contains("释义")
                || name.contains("解释")
                || name.contains("翻译")
                || name.contains("译文")
                || name.contains("意思")
                || name.contains("解析")
                || lower.contains("meaning")
                || lower == "back"
                || lower.contains("translation")
                || lower.contains("analysis"))
        {
            meaning = Some(idx);
        } else if audio_text.is_none()
            && (lower == "audiotext" || name.contains("听力原文") || lower.contains("transcript"))
        {
            audio_text = Some(idx);
        } else if audio.is_none()
            && (name.contains("发音") || name.contains("语音") || name.contains("音频") || lower.contains("audio") || lower.contains("sound"))
        {
            audio = Some(idx);
        } else if image.is_none() && (name.contains("图片") || lower == "image" || lower == "img" || lower.contains("picture")) {
            image = Some(idx);
        } else if rubric.is_none() && (lower == "rubric" || name.contains("题干") || name.contains("说明") || lower == "prompt") {
            rubric = Some(idx);
        } else if choices.is_none() && (lower == "choices" || name.contains("选项") || name.contains("候选") || lower == "options") {
            choices = Some(idx);
        } else if unit.is_none() && (lower == "unit" || name.contains("单元") || name.contains("章节")) {
            unit = Some(idx);
        } else if category.is_none() && (lower == "category" || name.contains("分类")) {
            category = Some(idx);
        } else if example_en.is_none()
            && ((name.contains("例句") && !name.contains("中")) || lower == "example" || lower == "sentence" || lower == "examples")
        {
            example_en = Some(idx);
        } else if example_zh.is_none()
            && ((name.contains("例句") && name.contains("中")) || name.contains("例句翻译"))
        {
            example_zh = Some(idx);
        }
    }

    // 2. 用样本内容启发式补全
    let col_count = field_names.len();
    for idx in 0..col_count {
        let samples: Vec<&str> = sample_notes
            .iter()
            .filter_map(|row| row.get(idx).map(String::as_str))
            .take(15)
            .collect();
        if samples.is_empty() {
            continue;
        }
        if audio.is_none() && samples.iter().any(|s| s.contains("[sound:")) {
            audio = Some(idx);
            continue;
        }
        if image.is_none() && samples.iter().any(|s| s.to_ascii_lowercase().contains("<img")) {
            image = Some(idx);
            continue;
        }
        if word.is_none() && samples.iter().any(|s| s.contains("{{c1::")) {
            word = Some(idx);
            continue;
        }
        if word.is_none()
            && samples
                .iter()
                .filter(|s| normalize_target_word(s).is_some())
                .count()
                * 2
                >= samples.len()
        {
            word = Some(idx);
            continue;
        }
        if phonetic.is_none()
            && Some(idx) != word
            && samples.iter().any(|s| {
                let clean = strip_html_preserve_lines(s);
                (clean.contains('[') && clean.contains(']')) || (clean.contains('/') && clean.len() < 48)
            })
        {
            phonetic = Some(idx);
            continue;
        }
        if meaning.is_none()
            && Some(idx) != word
            && samples.iter().any(|s| contains_cjk(&strip_html_preserve_lines(s)))
        {
            meaning = Some(idx);
        }
    }

    FieldMapping {
        word: word.unwrap_or(0),
        phonetic,
        meaning,
        audio,
        example_en,
        example_zh,
        rubric,
        choices,
        unit,
        category,
        image,
        audio_text,
    }
}

pub fn inspect_apkg(path: &Path) -> AppResult<ApkgInspection> {
    let file = File::open(path).map_err(|_| "无法打开选中的 .apkg 文件")?;
    let mut archive = ZipArchive::new(file).map_err(|_| "文件不是有效的 .apkg (ZIP) 组卡包")?;

    let media_map = match read_zip_entry(&mut archive, "media", 32 * 1024 * 1024)? {
        Some(bytes) => parse_media_map(&bytes).unwrap_or_default(),
        None => HashMap::new(),
    };

    let (_temp_db, conn) = open_anki_sqlite(&mut archive)?;
    let fallback_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("导入词库");
    let suggested_deck_name = read_deck_name(&conn, fallback_name);
    let (field_names, notes) = read_primary_notetype_and_notes(&conn)?;
    let suggested_mapping = auto_detect_mapping(&field_names, &notes);
    let deck_type = detect_deck_type(&field_names, &notes, suggested_mapping.word);

    let first_note = notes.first();
    let fields = field_names
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            let raw_sample = notes
                .iter()
                .filter_map(|r| r.get(index).map(String::as_str))
                .find(|s| !s.trim().is_empty())
                .or_else(|| first_note.and_then(|r| r.get(index).map(String::as_str)))
                .unwrap_or("");
            let preview_text = if let Some(snd) = extract_first_sound_tag(raw_sample) {
                format!("[音频: {snd}]")
            } else if let Some(img) = extract_first_image_src(raw_sample) {
                format!("[图片: {img}]")
            } else {
                let clean = strip_html_preserve_lines(raw_sample).replace('\n', " / ");
                clean.chars().take(36).collect()
            };
            FieldPreview {
                index,
                name,
                sample: preview_text,
            }
        })
        .collect();

    Ok(ApkgInspection {
        path: path.to_string_lossy().into_owned(),
        file_name: path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("deck.apkg")
            .to_owned(),
        suggested_deck_name,
        deck_type,
        total_notes: notes.len(),
        audio_count: media_map.len(),
        fields,
        suggested_mapping,
    })
}

pub fn extract_apkg_words(
    path: &Path,
    deck_type: &str,
    mapping: &FieldMapping,
    media_dest_dir: &Path,
) -> AppResult<Vec<ParsedWord>> {
    let file = File::open(path).map_err(|_| "无法打开选中的 .apkg 文件")?;
    let mut archive = ZipArchive::new(file).map_err(|_| "文件不是有效的 .apkg 组卡包")?;

    let media_map = match read_zip_entry(&mut archive, "media", 32 * 1024 * 1024)? {
        Some(bytes) => parse_media_map(&bytes).unwrap_or_default(),
        None => HashMap::new(),
    };

    let (_temp_db, conn) = open_anki_sqlite(&mut archive)?;
    let (field_names, notes) = read_primary_notetype_and_notes(&conn)?;

    let mut seen_keys = HashSet::new();
    let mut parsed = Vec::new();
    let mut needed_media: HashMap<String, String> = HashMap::new();

    for cols in &notes {
        let Some(raw_target) = cols.get(mapping.word) else {
            continue;
        };

        let sound_name = mapping
            .audio
            .and_then(|i| cols.get(i))
            .and_then(|s| extract_first_sound_tag(s))
            .or_else(|| cols.iter().find_map(|c| extract_first_sound_tag(c)));
        let audio_file = sound_name.and_then(|snd| {
            let zip_entry = media_map.get(&snd)?;
            needed_media.insert(snd.clone(), zip_entry.clone());
            Some(snd)
        });

        let image_name = mapping
            .image
            .and_then(|i| cols.get(i))
            .and_then(|s| extract_first_image_src(s))
            .or_else(|| cols.iter().find_map(|c| extract_first_image_src(c)));
        let image_file = image_name.and_then(|img| {
            let zip_entry = media_map.get(&img)?;
            needed_media.insert(img.clone(), zip_entry.clone());
            Some(img)
        });

        if deck_type == "cloze" {
            let Some((prefix, answer, suffix)) = parse_cloze_text(raw_target) else {
                continue;
            };
            let dedup_key = format!("{}|{}|{}", prefix, answer, suffix).to_ascii_lowercase();
            if !seen_keys.insert(dedup_key) {
                continue;
            }
            let rubric = mapping
                .rubric
                .and_then(|i| cols.get(i))
                .map(|s| strip_html_preserve_lines(s).replace('\n', " "))
                .unwrap_or_default();
            let unit = mapping
                .unit
                .and_then(|i| cols.get(i))
                .map(|s| strip_html_preserve_lines(s).replace('\n', " "))
                .unwrap_or_default();
            let category = mapping
                .category
                .and_then(|i| cols.get(i))
                .map(|s| strip_html_preserve_lines(s).replace('\n', " "))
                .unwrap_or_default();
            let choices = mapping
                .choices
                .and_then(|i| cols.get(i))
                .map(|s| parse_choices(s))
                .unwrap_or_default();
            let audio_text = mapping
                .audio_text
                .and_then(|i| cols.get(i))
                .map(|s| strip_html_preserve_lines(s))
                .unwrap_or_default();
            let defs = mapping
                .meaning
                .and_then(|i| cols.get(i))
                .map(|s| parse_definitions(s, answer.contains(' ')))
                .unwrap_or_default();

            parsed.push(ParsedWord {
                word: answer.clone(),
                phonetic: String::new(),
                defs,
                examples: Vec::new(),
                audio_file,
                meta: CardMeta {
                    category,
                    unit,
                    rubric,
                    prefix,
                    answer,
                    suffix,
                    choices,
                    image_file,
                    audio_text,
                    analysis: String::new(),
                    ..CardMeta::default()
                },
            });
            continue;
        }

        if deck_type == "sentence" {
            let text = strip_html_preserve_lines(raw_target);
            let sentence: String = text.lines().collect::<Vec<_>>().join(" ").chars().take(1500).collect();
            let sentence = sentence.trim().to_owned();
            if sentence.is_empty() {
                continue;
            }
            if !seen_keys.insert(sentence.to_ascii_lowercase()) {
                continue;
            }

            let mut badges = Vec::new();
            let mut tip_parts = Vec::new();
            let mut sections = Vec::new();
            let mut unit = mapping
                .unit
                .and_then(|i| cols.get(i))
                .map(|s| strip_html_preserve_lines(s).replace('\n', " "))
                .unwrap_or_default();
            let mut category = mapping
                .category
                .and_then(|i| cols.get(i))
                .map(|s| strip_html_preserve_lines(s).replace('\n', " "))
                .unwrap_or_default();

            for (i, raw_col) in cols.iter().enumerate() {
                if i == mapping.word || Some(i) == mapping.audio || Some(i) == mapping.image {
                    continue;
                }
                let plain = strip_html_preserve_lines(raw_col);
                if plain.is_empty() {
                    continue;
                }
                let fname = field_names.get(i).map(String::as_str).unwrap_or("");
                let flower = fname.trim().to_ascii_lowercase();

                if is_tip_field(fname) {
                    tip_parts.push(plain.replace('\n', " "));
                    continue;
                }
                if let Some(prefix) = is_badge_field(fname) {
                    let single = plain.replace('\n', " ");
                    if flower == "category" && category.is_empty() {
                        category = single.clone();
                    } else if flower == "unit" && unit.is_empty() {
                        unit = single.clone();
                    }
                    let label = format!("{prefix}{single}");
                    if !badges.iter().any(|b: &String| b == &label) {
                        badges.push(label);
                    }
                    continue;
                }

                let rich_html = sanitize_rich_html(raw_col);
                let label = friendly_section_label(fname);
                if !rich_html.is_empty() {
                    sections.push(AnalysisSection {
                        label,
                        html: rich_html,
                        text: plain,
                    });
                }
            }

            let analysis = if !sections.is_empty() {
                sections
                    .iter()
                    .map(|s| s.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n\n")
            } else {
                mapping
                    .meaning
                    .and_then(|i| cols.get(i))
                    .map(|s| strip_html_preserve_lines(s))
                    .unwrap_or_default()
            };

            parsed.push(ParsedWord {
                word: sentence,
                phonetic: String::new(),
                defs: Vec::new(),
                examples: Vec::new(),
                audio_file,
                meta: CardMeta {
                    category,
                    unit,
                    image_file,
                    analysis,
                    badges,
                    tip: tip_parts.join(" · "),
                    sections,
                    ..CardMeta::default()
                },
            });
            continue;
        }

        // 默认单词/短语模式
        let Some(word) = normalize_target_word(raw_target) else {
            continue;
        };
        if !seen_keys.insert(word.to_ascii_lowercase()) {
            continue;
        }

        let phonetic = mapping
            .phonetic
            .and_then(|i| cols.get(i))
            .map(|s| strip_html_preserve_lines(s).replace('\n', " · "))
            .unwrap_or_default();

        let is_phrase = word.contains(' ');
        let defs = mapping
            .meaning
            .and_then(|i| cols.get(i))
            .map(|s| parse_definitions(s, is_phrase))
            .unwrap_or_else(|| parse_definitions("", is_phrase));

        let examples = pair_examples(
            mapping.example_en.and_then(|i| cols.get(i).map(String::as_str)),
            mapping.example_zh.and_then(|i| cols.get(i).map(String::as_str)),
        );

        let mut sections = Vec::new();
        for (i, raw_col) in cols.iter().enumerate() {
            if i == mapping.word
                || Some(i) == mapping.phonetic
                || Some(i) == mapping.meaning
                || Some(i) == mapping.audio
                || Some(i) == mapping.example_en
                || Some(i) == mapping.example_zh
                || Some(i) == mapping.image
            {
                continue;
            }
            let plain = strip_html_preserve_lines(raw_col);
            let trimmed = plain.trim();
            if trimmed.is_empty()
                || matches!(trimmed.to_ascii_lowercase().as_str(), "无" | "暂无" | "none" | "n/a" | "-")
            {
                continue;
            }
            let fname = field_names.get(i).map(String::as_str).unwrap_or("");
            let rich_html = sanitize_rich_html(raw_col);
            if !rich_html.is_empty() {
                sections.push(AnalysisSection {
                    label: friendly_section_label(fname),
                    html: rich_html,
                    text: plain,
                });
            }
        }
        let analysis = sections
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");

        parsed.push(ParsedWord {
            word,
            phonetic,
            defs,
            examples,
            audio_file,
            meta: CardMeta {
                image_file,
                analysis,
                sections,
                ..CardMeta::default()
            },
        });
    }

    if parsed.is_empty() {
        let msg = match deck_type {
            "cloze" => "未在所选字段中找到 {{c1::...}} 填空语法，请检查卡片类型或字段映射",
            "sentence" => "未解析出有效的长难句内容，请调整字段映射",
            _ => "所选「单词/短语字段」未解析出有效的英文单词或短语，请调整字段映射或切换为「语法填空 / 长难句」",
        };
        return Err(msg.into());
    }

    // 按需解包被引用的离线音频与图片文件（兼容新版 anki21b 单个文件的 Zstd 压缩封装）
    if !needed_media.is_empty() {
        fs::create_dir_all(media_dest_dir).map_err(|e| format!("创建离线媒体目录失败：{e}"))?;
        for (target_filename, zip_key) in needed_media {
            if let Ok(Some(raw_media)) = read_zip_entry(&mut archive, &zip_key, 16 * 1024 * 1024) {
                if let Ok(media_bytes) = maybe_decompress_zstd(&raw_media) {
                    let _ = fs::write(media_dest_dir.join(&target_filename), media_bytes);
                }
            }
        }
    }

    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_anki_html_pos_examples_and_sound_tags() {
        assert_eq!(
            normalize_target_word("<div>  in   absence  of </div>"),
            Some("in absence of".into())
        );
        let defs = parse_definitions(
            "<a class='pos_v'>v.</a>放弃；抛弃；放纵<br><a class='pos_n'>n.</a>放纵",
            false,
        );
        assert_eq!(defs.len(), 2);
        assert_eq!(defs[0].pos, "v.");
        assert_eq!(defs[0].cls, "pos-v");
        assert_eq!(defs[0].text, "放弃；抛弃；放纵");
        assert_eq!(defs[1].pos, "n.");

        let examples = pair_examples(
            Some("(1) Those who abandon despair succeed.<br>(2) He signed with abandon."),
            Some("(1) 不绝望者终将成功。<br>(2) 他无所顾忌地签了字。"),
        );
        assert_eq!(examples.len(), 2);
        assert_eq!(examples[0].en, "Those who abandon despair succeed.");
        assert_eq!(examples[0].zh, "不绝望者终将成功。");

        assert_eq!(
            extract_first_sound_tag(" [sound:youdao-9c926e3d.mp3] "),
            Some("youdao-9c926e3d.mp3".into())
        );
    }

    #[test]
    fn decodes_protobuf_media_entries() {
        // MediaEntries { entries: [ MediaEntry { name: "word.mp3", size: 120 } ] }
        let mut entry = Vec::new();
        entry.push(0x0A); // field 1 (name), wire 2
        entry.push(8);
        entry.extend_from_slice(b"word.mp3");
        entry.push(0x10); // field 2 (size), wire 0
        entry.push(120);

        let mut root = Vec::new();
        root.push(0x0A); // field 1 (entries), wire 2
        root.push(entry.len() as u8);
        root.extend_from_slice(&entry);

        let map = parse_media_map(&root).unwrap();
        assert_eq!(map.get("word.mp3").map(String::as_str), Some("0"));
    }

    #[test]
    fn parses_cloze_and_image_tags() {
        assert_eq!(
            parse_cloze_text("She's {{c1::taking}} a picture."),
            Some(("She's".into(), "taking".into(), "a picture.".into()))
        );
        assert_eq!(
            parse_cloze_text("dance <br />{{c1::dancing}}"),
            Some(("dance".into(), "dancing".into(), "".into()))
        );
        assert_eq!(
            extract_first_image_src("<img src=\"rsz_egu_art_u001_1_001_v2.jpg\" />"),
            Some("rsz_egu_art_u001_1_001_v2.jpg".into())
        );
    }

    #[test]
    fn sanitizes_kindle_rich_html_and_drops_unsafe_tags() {
        let raw = r#"<span class="kindle-cn-bold">意群训练：</span><span class="kindle-cn-underline" onclick="alert(1)">That sex ratio</span> <span class="kindle-cn-specialtext-dot">which</span><script>bad()</script><style>.x{}</style><a href="javascript:void(0)">link</a><br/><span class="kaiti">译文</span>"#;
        let clean = sanitize_rich_html(raw);
        assert!(clean.contains(r#"<span class="kindle-cn-bold">意群训练：</span>"#));
        assert!(clean.contains(r#"<span class="kindle-cn-underline">That sex ratio</span>"#));
        assert!(clean.contains(r#"<span class="kindle-cn-specialtext-dot">which</span>"#));
        assert!(clean.contains(r#"<span class="kaiti">译文</span>"#));
        assert!(clean.contains("<br>"));
        assert!(!clean.contains("onclick"));
        assert!(!clean.contains("script"));
        assert!(!clean.contains("style"));
        assert!(!clean.contains("javascript"));
        assert!(!clean.contains("<a"));
    }

    #[test]
    fn detects_en_field_name_for_gre_style_decks() {
        let fields = vec![
            "en".into(),
            "category".into(),
            "idx".into(),
            "parts".into(),
            "mark".into(),
            "cn".into(),
            "tips".into(),
            "explain".into(),
            "type".into(),
            "score".into(),
        ];
        let notes = vec![vec![
            "That sex ratio will be favored.".into(),
            "gre".into(),
            "001".into(),
            "意群训练".into(),
            "标志".into(),
            "译文".into(),
            "注意倒装".into(),
            "解释".into(),
            "倒装+省略".into(),
            "5".into(),
        ]];
        let mapping = auto_detect_mapping(&fields, &notes);
        assert_eq!(mapping.word, 0);
        assert_eq!(mapping.category, Some(1));
    }
}
