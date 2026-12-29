pub mod apkg;

use crate::{models::AppResult, registry::Package};
use apkg::{extract_apkg_words, inspect_apkg, sanitize_media_filename, CardMeta, ImportApkgInput, WordDef, WordExample};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::Local;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{AppHandle, Manager, WebviewWindow};

pub const ID: &str = "vocab-typer";
pub const PERMISSION: &str = "native.vocab";
const POINTER_FILE: &str = "vocab-storage.json";
const DB_FILE: &str = "vocab.sqlite3";

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoragePointer {
    custom_dir: Option<String>,
}

pub struct Service {
    config_dir: PathBuf,
    lock: Mutex<()>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckSummary {
    pub id: String,
    pub name: String,
    pub deck_type: String,
    pub total_words: usize,
    pub learned_words: usize,
    pub daily_goal: u32,
    pub order: String,
    pub today_learned: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyWord {
    pub id: i64,
    pub deck_id: String,
    pub word: String,
    pub phonetic: String,
    pub defs: Vec<WordDef>,
    pub examples: Vec<WordExample>,
    pub audio_file: Option<String>,
    pub mistake_count: u32,
    pub srs_stage: u32,
    #[serde(default)]
    pub meta: CardMeta,
}

pub fn authorized(package: &Package) -> bool {
    package.official
        && package.manifest.id == ID
        && package.manifest.permissions.contains(PERMISSION)
}

impl Service {
    pub fn new(config_dir: PathBuf) -> Self {
        Self {
            config_dir,
            lock: Mutex::new(()),
        }
    }

    fn default_data_dir(&self) -> PathBuf {
        self.config_dir.join("vocab-data")
    }

    fn pointer_path(&self) -> PathBuf {
        self.config_dir.join(POINTER_FILE)
    }

    pub fn active_data_dir(&self) -> PathBuf {
        if let Ok(bytes) = fs::read(self.pointer_path()) {
            if let Ok(ptr) = serde_json::from_slice::<StoragePointer>(&bytes) {
                if let Some(dir) = ptr.custom_dir.filter(|s| !s.trim().is_empty()) {
                    let p = PathBuf::from(dir);
                    if p.is_absolute() {
                        return p;
                    }
                }
            }
        }
        self.default_data_dir()
    }

    fn open_db(&self) -> AppResult<(PathBuf, Connection)> {
        let dir = self.active_data_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("无法创建词库存储目录 ({})：{e}", dir.display()))?;
        let db_path = dir.join(DB_FILE);
        let conn = Connection::open(&db_path).map_err(|e| format!("无法打开词库数据库：{e}"))?;
        init_schema(&conn)?;
        seed_builtin_decks_if_empty(&conn)?;
        Ok((dir, conn))
    }

    pub fn clear_all_data(&self) -> AppResult<()> {
        let _guard = self.lock.lock().unwrap();
        let dir = self.active_data_dir();
        if dir.exists() {
            let _ = fs::remove_file(dir.join(DB_FILE));
            let _ = fs::remove_dir_all(dir.join("media"));
        }
        let _ = fs::remove_file(self.pointer_path());
        Ok(())
    }

    pub fn snapshot(&self) -> AppResult<Value> {
        let _guard = self.lock.lock().unwrap();
        let (dir, conn) = self.open_db()?;
        build_snapshot(&conn, &dir, &self.default_data_dir())
    }

    pub fn study_queue(&self, deck_id: &str, mode: &str) -> AppResult<Vec<StudyWord>> {
        let _guard = self.lock.lock().unwrap();
        let (_dir, conn) = self.open_db()?;
        query_study_queue(&conn, deck_id, mode)
    }

    pub fn record_word(&self, word_id: i64, had_error: bool, peeked: bool) -> AppResult<Value> {
        let _guard = self.lock.lock().unwrap();
        let (dir, conn) = self.open_db()?;
        let now = chrono::Utc::now().timestamp();
        let today = Local::now().format("%Y-%m-%d").to_string();

        let (deck_id, prev_stage): (String, u32) = conn
            .query_row(
                "SELECT deck_id, srs_stage FROM words WHERE id = ?1",
                [word_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| "未找到对应词条记录")?;

        if had_error {
            // 触发错误：重置至短期回炉间隔并记入错词本
            let next_due = now + 6 * 3600;
            conn.execute(
                "UPDATE words SET srs_stage = 1, due_at = ?1, mistake_count = mistake_count + 1, in_mistakes = 1, last_studied_at = ?2 WHERE id = ?3",
                params![next_due, now, word_id],
            )
            .map_err(|e| e.to_string())?;
        } else {
            // 无感自动 SRS 排期
            let next_stage = if peeked {
                prev_stage.max(1)
            } else {
                (prev_stage + 1).min(6)
            };
            let interval_secs: i64 = match next_stage {
                1 => 24 * 3600,
                2 => 3 * 24 * 3600,
                3 => 7 * 24 * 3600,
                4 => 15 * 24 * 3600,
                5 => 30 * 24 * 3600,
                _ => 60 * 24 * 3600,
            };
            let clear_mistake = if peeked { 1 } else { 0 };
            conn.execute(
                "UPDATE words SET srs_stage = ?1, due_at = ?2, in_mistakes = CASE WHEN ?3 = 0 THEN 0 ELSE in_mistakes END, last_studied_at = ?4 WHERE id = ?5",
                params![next_stage, now + interval_secs, clear_mistake, now, word_id],
            )
            .map_err(|e| e.to_string())?;

            if prev_stage == 0 {
                conn.execute(
                    "INSERT INTO study_log (study_date, deck_id, new_count, review_count) VALUES (?1, ?2, 1, 0)
                     ON CONFLICT(study_date, deck_id) DO UPDATE SET new_count = new_count + 1",
                    params![today, deck_id],
                )
                .map_err(|e| e.to_string())?;
            } else {
                conn.execute(
                    "INSERT INTO study_log (study_date, deck_id, new_count, review_count) VALUES (?1, ?2, 0, 1)
                     ON CONFLICT(study_date, deck_id) DO UPDATE SET review_count = review_count + 1",
                    params![today, deck_id],
                )
                .map_err(|e| e.to_string())?;
            }
        }

        build_snapshot(&conn, &dir, &self.default_data_dir())
    }

    pub fn update_plan(&self, deck_id: &str, daily_goal: u32, order: &str) -> AppResult<Value> {
        let _guard = self.lock.lock().unwrap();
        let (dir, conn) = self.open_db()?;
        let goal = daily_goal.clamp(5, 500);
        let ord = if order == "random" { "random" } else { "seq" };
        conn.execute(
            "UPDATE decks SET daily_goal = ?1, study_order = ?2 WHERE id = ?3",
            params![goal, ord, deck_id],
        )
        .map_err(|e| e.to_string())?;
        build_snapshot(&conn, &dir, &self.default_data_dir())
    }

    pub fn delete_deck(&self, deck_id: &str) -> AppResult<Value> {
        let _guard = self.lock.lock().unwrap();
        let (dir, conn) = self.open_db()?;
        let total_decks: i64 = conn
            .query_row("SELECT COUNT(*) FROM decks", [], |r| r.get(0))
            .unwrap_or(1);
        if total_decks <= 1 {
            return Err("请至少保留一个学习词库".into());
        }
        conn.execute("DELETE FROM words WHERE deck_id = ?1", [deck_id])
            .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM study_log WHERE deck_id = ?1", [deck_id])
            .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM decks WHERE id = ?1", [deck_id])
            .map_err(|e| e.to_string())?;
        let media_dir = dir.join("media").join(deck_id);
        if media_dir.exists() {
            let _ = fs::remove_dir_all(media_dir);
        }
        build_snapshot(&conn, &dir, &self.default_data_dir())
    }

    pub fn clear_mistakes(&self) -> AppResult<Value> {
        let _guard = self.lock.lock().unwrap();
        let (dir, conn) = self.open_db()?;
        conn.execute("UPDATE words SET in_mistakes = 0", [])
            .map_err(|e| e.to_string())?;
        build_snapshot(&conn, &dir, &self.default_data_dir())
    }

    pub fn save_settings(&self, settings: &Value) -> AppResult<()> {
        let _guard = self.lock.lock().unwrap();
        let (_dir, conn) = self.open_db()?;
        let raw = serde_json::to_string(settings).map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO settings (key, val) VALUES ('preferences', ?1)
             ON CONFLICT(key) DO UPDATE SET val = excluded.val",
            [raw],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn import_apkg(&self, input: ImportApkgInput) -> AppResult<Value> {
        let deck_name = input.deck_name.trim();
        if deck_name.is_empty() {
            return Err("词库名称不能为空".into());
        }
        let deck_id = format!("apkg-{}", chrono::Utc::now().timestamp_millis());
        let data_dir = {
            let _guard = self.lock.lock().unwrap();
            self.active_data_dir()
        };
        let media_dest = data_dir.join("media").join(&deck_id);
        let deck_type = match input.deck_type.as_str() {
            "cloze" => "cloze",
            "sentence" => "sentence",
            _ => "vocab",
        };
        let parsed_words = extract_apkg_words(Path::new(&input.path), deck_type, &input.mapping, &media_dest)?;

        let _guard = self.lock.lock().unwrap();
        let (dir, mut conn) = self.open_db()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let goal = input.daily_goal.clamp(5, 500);
        let ord = if input.order == "random" { "random" } else { "seq" };

        tx.execute(
            "INSERT INTO decks (id, name, deck_type, daily_goal, study_order, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![deck_id, deck_name, deck_type, goal, ord, chrono::Utc::now().timestamp()],
        )
        .map_err(|e| format!("保存词库信息失败：{e}"))?;

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO words (deck_id, ord, word, phonetic, defs_json, examples_json, audio_file, meta_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                )
                .map_err(|e| e.to_string())?;
            for (idx, w) in parsed_words.iter().enumerate() {
                let defs_json = serde_json::to_string(&w.defs).unwrap_or_else(|_| "[]".into());
                let ex_json = serde_json::to_string(&w.examples).unwrap_or_else(|_| "[]".into());
                let meta_json = serde_json::to_string(&w.meta).unwrap_or_else(|_| "{}".into());
                stmt.execute(params![
                    deck_id,
                    idx as i64,
                    w.word,
                    w.phonetic,
                    defs_json,
                    ex_json,
                    w.audio_file,
                    meta_json
                ])
                .map_err(|e| format!("写入词条失败：{e}"))?;
            }
        }
        tx.commit().map_err(|e| format!("提交词库事务失败：{e}"))?;

        let mut snap = build_snapshot(&conn, &dir, &self.default_data_dir())?;
        snap["importedDeckId"] = json!(deck_id);
        snap["importedCount"] = json!(parsed_words.len());
        Ok(snap)
    }

    pub fn relocate_storage(&self, target_path: &str, migrate: bool) -> AppResult<Value> {
        let trimmed = target_path.trim();
        if trimmed.is_empty() {
            return Err("存储路径不能为空".into());
        }
        let target = PathBuf::from(trimmed);
        if !target.is_absolute() {
            return Err("请填写完整的绝对目录路径".into());
        }

        let _guard = self.lock.lock().unwrap();
        let current = self.active_data_dir();
        fs::create_dir_all(&target).map_err(|e| format!("无法创建目标目录：{e}"))?;

        // 验证可写性
        let probe = target.join(".vocab_write_probe");
        fs::write(&probe, b"ok").map_err(|_| "目标目录无写入权限，请更换路径")?;
        let _ = fs::remove_file(&probe);

        if current != target && migrate && current.exists() {
            let src_db = current.join(DB_FILE);
            let dst_db = target.join(DB_FILE);
            if src_db.is_file() && !dst_db.is_file() {
                fs::copy(&src_db, &dst_db).map_err(|e| format!("迁移词库数据库失败：{e}"))?;
            }
            let src_media = current.join("media");
            let dst_media = target.join("media");
            if src_media.is_dir() {
                copy_dir_recursive(&src_media, &dst_media)?;
            }
        }

        let custom = if target == self.default_data_dir() {
            None
        } else {
            Some(target.to_string_lossy().into_owned())
        };
        fs::create_dir_all(&self.config_dir).map_err(|e| e.to_string())?;
        let ptr_bytes = serde_json::to_vec(&StoragePointer { custom_dir: custom }).map_err(|e| e.to_string())?;
        fs::write(self.pointer_path(), ptr_bytes).map_err(|e| format!("保存存储配置失败：{e}"))?;

        let (dir, conn) = self.open_db()?;
        build_snapshot(&conn, &dir, &self.default_data_dir())
    }

    pub fn read_word_audio(&self, deck_id: &str, audio_file: &str) -> AppResult<Option<String>> {
        if !crate::registry::valid_id(deck_id) {
            return Ok(None);
        }
        let Some(clean_file) = sanitize_media_filename(audio_file) else {
            return Ok(None);
        };
        let path = self.active_data_dir().join("media").join(deck_id).join(clean_file);
        let Ok(bytes) = fs::read(path) else {
            return Ok(None);
        };
        if bytes.len() > 12 * 1024 * 1024 {
            return Ok(None);
        }
        Ok(Some(STANDARD.encode(bytes)))
    }

    pub fn read_word_image(&self, deck_id: &str, image_file: &str) -> AppResult<Option<String>> {
        if !crate::registry::valid_id(deck_id) {
            return Ok(None);
        }
        let Some(clean_file) = sanitize_media_filename(image_file) else {
            return Ok(None);
        };
        let path = self.active_data_dir().join("media").join(deck_id).join(&clean_file);
        let Ok(bytes) = fs::read(path) else {
            return Ok(None);
        };
        if bytes.len() > 8 * 1024 * 1024 {
            return Ok(None);
        }
        let lower = clean_file.to_ascii_lowercase();
        let mime = if lower.ends_with(".png") {
            "image/png"
        } else if lower.ends_with(".webp") {
            "image/webp"
        } else if lower.ends_with(".gif") {
            "image/gif"
        } else if lower.ends_with(".svg") {
            "image/svg+xml"
        } else {
            "image/jpeg"
        };
        Ok(Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes))))
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> AppResult<()> {
    fs::create_dir_all(dst).map_err(|e| format!("创建目录失败：{e}"))?;
    for entry in fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let ty = entry.file_type().map_err(|e| e.to_string())?;
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &to)?;
        } else if ty.is_file() && !to.exists() {
            fs::copy(entry.path(), &to).map_err(|e| format!("复制离线音频文件失败：{e}"))?;
        }
    }
    Ok(())
}

fn compute_dir_size(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut sum = 0u64;
    for entry in entries.flatten() {
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                sum += meta.len();
            } else if meta.is_dir() {
                sum += compute_dir_size(&entry.path());
            }
        }
    }
    sum
}

fn init_schema(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS decks (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            deck_type TEXT NOT NULL DEFAULT 'vocab',
            daily_goal INTEGER NOT NULL DEFAULT 30,
            study_order TEXT NOT NULL DEFAULT 'seq',
            created_at INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS words (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            deck_id TEXT NOT NULL,
            ord INTEGER NOT NULL DEFAULT 0,
            word TEXT NOT NULL,
            phonetic TEXT NOT NULL DEFAULT '',
            defs_json TEXT NOT NULL DEFAULT '[]',
            examples_json TEXT NOT NULL DEFAULT '[]',
            audio_file TEXT,
            meta_json TEXT NOT NULL DEFAULT '{}',
            srs_stage INTEGER NOT NULL DEFAULT 0,
            due_at INTEGER NOT NULL DEFAULT 0,
            mistake_count INTEGER NOT NULL DEFAULT 0,
            in_mistakes INTEGER NOT NULL DEFAULT 0,
            last_studied_at INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS idx_words_deck_stage ON words(deck_id, srs_stage, due_at, ord);
        CREATE INDEX IF NOT EXISTS idx_words_mistakes ON words(in_mistakes, mistake_count DESC);
        CREATE TABLE IF NOT EXISTS study_log (
            study_date TEXT NOT NULL,
            deck_id TEXT NOT NULL,
            new_count INTEGER NOT NULL DEFAULT 0,
            review_count INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (study_date, deck_id)
        );
        CREATE TABLE IF NOT EXISTS settings (
            key TEXT PRIMARY KEY,
            val TEXT NOT NULL
        );",
    )
    .map_err(|e| format!("初始化词库表结构失败：{e}"))?;
    let _ = conn.execute("ALTER TABLE decks ADD COLUMN deck_type TEXT NOT NULL DEFAULT 'vocab'", []);
    let _ = conn.execute("ALTER TABLE words ADD COLUMN meta_json TEXT NOT NULL DEFAULT '{}'", []);
    Ok(())
}

fn seed_builtin_decks_if_empty(conn: &Connection) -> AppResult<()> {
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM decks", [], |r| r.get(0))
        .unwrap_or(0);
    if count > 0 {
        return Ok(());
    }

    conn.execute(
        "INSERT INTO decks (id, name, daily_goal, study_order, created_at) VALUES ('starter-core', '核心英语词汇与短语（内置示例）', 30, 'seq', ?1)",
        [chrono::Utc::now().timestamp()],
    )
    .map_err(|e| e.to_string())?;

    let samples = [
        (
            "abandon",
            "/əˈbændən/",
            json!([{"pos":"v.","cls":"pos-v","text":"放弃；抛弃"},{"pos":"n.","cls":"pos-n","text":"放纵；任性"}]),
            json!([
                {"en":"Those who abandon themselves to despair cannot succeed.","zh":"那些自暴自弃的人无法成功。"},
                {"en":"He signed cheques with careless abandon.","zh":"他无所顾忌地乱开支票。"}
            ]),
        ),
        (
            "in absence of",
            "/ɪn ˈæbsəns əv/",
            json!([{"pos":"phr.","cls":"pos-phr","text":"在缺乏…的情况下；当…不在时"}]),
            json!([
                {"en":"In absence of firm evidence, the case was dismissed.","zh":"由于缺乏确凿证据，该案被驳回。"},
                {"en":"Who will lead the team in absence of the manager?","zh":"经理不在时谁来带领团队？"}
            ]),
        ),
        (
            "abolish",
            "/əˈbɑːlɪʃ/",
            json!([{"pos":"v.","cls":"pos-v","text":"废除；革除（法律、制度、习俗）"}]),
            json!([
                {"en":"Abraham Lincoln abolished slavery in the United States.","zh":"亚伯拉罕·林肯在美国废除了奴隶制。"},
                {"en":"Outdated customs ought to be abolished.","zh":"过时的陋习应当予以废除。"}
            ]),
        ),
        (
            "abrupt",
            "/əˈbrʌpt/",
            json!([{"pos":"adj.","cls":"pos-adj","text":"突然的；唐突的；陡峭的"}]),
            json!([
                {"en":"His speech came to an abrupt stop.","zh":"他的演讲突然停止了。"},
                {"en":"The river takes an abrupt bend to the west.","zh":"这条河突然向西急转弯。"}
            ]),
        ),
        (
            "take charge of",
            "/teɪk tʃɑːrdʒ əv/",
            json!([{"pos":"phr.","cls":"pos-phr","text":"接管；负责处理"}]),
            json!([
                {"en":"She was asked to take charge of the new department.","zh":"她被委派负责新部门。"},
                {"en":"Take charge of your own schedule every morning.","zh":"每天清晨掌控好你自己的日程。"}
            ]),
        ),
        (
            "absorb",
            "/əbˈzɔːrb/",
            json!([{"pos":"v.","cls":"pos-v","text":"吸收；吸引全部注意力"}]),
            json!([
                {"en":"She was completely absorbed in her book.","zh":"她全神贯注于书本之中。"},
                {"en":"Black walls absorb heat during the day.","zh":"深色墙壁在白天吸收热量。"}
            ]),
        ),
        (
            "abundant",
            "/əˈbʌndənt/",
            json!([{"pos":"adj.","cls":"pos-adj","text":"丰富的；充裕的"}]),
            json!([
                {"en":"Birds gather in places where food is abundant.","zh":"鸟类聚集在食物丰盛的地方。"},
                {"en":"The region is abundant in natural resources.","zh":"该地区自然资源十分丰富。"}
            ]),
        ),
        (
            "accelerate",
            "/əkˈseləreɪt/",
            json!([{"pos":"v.","cls":"pos-v","text":"加速；促进"}]),
            json!([
                {"en":"The runner accelerated on the final lap.","zh":"赛跑选手在最后一圈加速冲刺。"},
                {"en":"Warm weather tends to accelerate plant growth.","zh":"温暖的天气往往会加速植物生长。"}
            ]),
        ),
        (
            "keep pace with",
            "/kiːp peɪs wɪð/",
            json!([{"pos":"phr.","cls":"pos-phr","text":"跟上…的步伐；与…并驾齐驱"}]),
            json!([
                {"en":"We must keep pace with rapid technological change.","zh":"我们必须跟上技术快速变革的步伐。"}
            ]),
        ),
        (
            "resilient",
            "/rɪˈzɪliənt/",
            json!([{"pos":"adj.","cls":"pos-adj","text":"有韧性的；能迅速恢复的"}]),
            json!([
                {"en":"Local communities proved remarkably resilient.","zh":"当地社区展现出了非凡的韧性。"}
            ]),
        ),
    ];

    for (ord, (word, phonetic, defs, examples)) in samples.into_iter().enumerate() {
        conn.execute(
            "INSERT INTO words (deck_id, ord, word, phonetic, defs_json, examples_json) VALUES ('starter-core', ?1, ?2, ?3, ?4, ?5)",
            params![ord as i64, word, phonetic, defs.to_string(), examples.to_string()],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn row_to_study_word(row: &rusqlite::Row<'_>) -> rusqlite::Result<StudyWord> {
    let defs_str: String = row.get(4)?;
    let ex_str: String = row.get(5)?;
    let meta_str: String = row.get(9).unwrap_or_else(|_| "{}".into());
    Ok(StudyWord {
        id: row.get(0)?,
        deck_id: row.get(1)?,
        word: row.get(2)?,
        phonetic: row.get(3)?,
        defs: serde_json::from_str(&defs_str).unwrap_or_default(),
        examples: serde_json::from_str(&ex_str).unwrap_or_default(),
        audio_file: row.get(6)?,
        mistake_count: row.get(7)?,
        srs_stage: row.get(8)?,
        meta: serde_json::from_str(&meta_str).unwrap_or_default(),
    })
}

fn query_study_queue(conn: &Connection, deck_id: &str, mode: &str) -> AppResult<Vec<StudyWord>> {
    if mode == "mistakes" {
        let mut stmt = conn
            .prepare(
                "SELECT id, deck_id, word, phonetic, defs_json, examples_json, audio_file, mistake_count, srs_stage, meta_json
                 FROM words WHERE in_mistakes = 1 ORDER BY mistake_count DESC, id ASC LIMIT 120",
            )
            .map_err(|e| e.to_string())?;
        let items = stmt
            .query_map([], row_to_study_word)
            .map_err(|e| e.to_string())?
            .flatten()
            .collect();
        return Ok(items);
    }

    let (daily_goal, order): (u32, String) = conn
        .query_row(
            "SELECT daily_goal, study_order FROM decks WHERE id = ?1",
            [deck_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((30, "seq".into()));

    let now = chrono::Utc::now().timestamp();
    let today = Local::now().format("%Y-%m-%d").to_string();
    let today_new: u32 = conn
        .query_row(
            "SELECT new_count FROM study_log WHERE study_date = ?1 AND deck_id = ?2",
            params![today, deck_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let mut seen_ids = std::collections::HashSet::new();
    let mut queue = Vec::new();

    // 1. 到期需要复习的 SRS 词条优先入队
    {
        let mut stmt = conn
            .prepare(
                "SELECT id, deck_id, word, phonetic, defs_json, examples_json, audio_file, mistake_count, srs_stage, meta_json
                 FROM words WHERE deck_id = ?1 AND srs_stage > 0 AND due_at <= ?2
                 ORDER BY due_at ASC LIMIT 60",
            )
            .map_err(|e| e.to_string())?;
        let due = stmt
            .query_map(params![deck_id, now], row_to_study_word)
            .map_err(|e| e.to_string())?;
        for w in due.flatten() {
            seen_ids.insert(w.id);
            queue.push(w);
        }
    }

    // 2. 今日剩余新词配额（若今日配额已完成，仍提供下一批词以便继续自主加练）
    let remaining_new = daily_goal.saturating_sub(today_new).max(20) as i64;
    let order_clause = if order == "random" { "RANDOM()" } else { "ord ASC" };
    let sql = format!(
        "SELECT id, deck_id, word, phonetic, defs_json, examples_json, audio_file, mistake_count, srs_stage, meta_json
         FROM words WHERE deck_id = ?1 AND srs_stage = 0 ORDER BY {order_clause} LIMIT ?2"
    );
    let mut fresh = Vec::new();
    {
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![deck_id, remaining_new], row_to_study_word)
            .map_err(|e| e.to_string())?;
        for w in rows.flatten() {
            if seen_ids.insert(w.id) {
                fresh.push(w);
            }
        }
    }

    // 3. 从本词库历史错词中随机抽取一部分，打散插入新学习单词队列中
    let mistake_limit = (remaining_new / 4).clamp(2, 10);
    let mut mistake_pool = Vec::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT id, deck_id, word, phonetic, defs_json, examples_json, audio_file, mistake_count, srs_stage, meta_json
                 FROM words
                 WHERE deck_id = ?1 AND (in_mistakes = 1 OR mistake_count > 0)
                 ORDER BY in_mistakes DESC, RANDOM()
                 LIMIT ?2",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![deck_id, mistake_limit], row_to_study_word)
            .map_err(|e| e.to_string())?;
        for w in rows.flatten() {
            if seen_ids.insert(w.id) {
                mistake_pool.push(w);
            }
        }
    }
    if !mistake_pool.is_empty() {
        use rand::Rng;
        let mut rng = rand::thread_rng();
        for m in mistake_pool {
            let pos = if fresh.is_empty() {
                0
            } else {
                rng.gen_range(0..=fresh.len())
            };
            fresh.insert(pos, m);
        }
    }
    queue.extend(fresh);

    // 4. 若词库已全部学完且暂无到期词，返回词库循环巩固队列
    if queue.is_empty() {
        let fallback_sql = format!(
            "SELECT id, deck_id, word, phonetic, defs_json, examples_json, audio_file, mistake_count, srs_stage, meta_json
             FROM words WHERE deck_id = ?1 ORDER BY due_at ASC, {order_clause} LIMIT 40"
        );
        let mut stmt = conn.prepare(&fallback_sql).map_err(|e| e.to_string())?;
        let items = stmt
            .query_map([deck_id], row_to_study_word)
            .map_err(|e| e.to_string())?;
        queue.extend(items.flatten());
    }

    Ok(queue)
}

fn build_snapshot(conn: &Connection, active_dir: &Path, default_dir: &Path) -> AppResult<Value> {
    let today = Local::now().format("%Y-%m-%d").to_string();
    let mut decks = Vec::new();
    {
        let mut stmt = conn
            .prepare("SELECT id, name, deck_type, daily_goal, study_order FROM decks ORDER BY created_at DESC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, u32>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })
            .map_err(|e| e.to_string())?;

        for row in rows.flatten() {
            let (id, name, deck_type, daily_goal, order) = row;
            let total_words: usize = conn
                .query_row("SELECT COUNT(*) FROM words WHERE deck_id = ?1", [&id], |r| r.get(0))
                .unwrap_or(0);
            let learned_words: usize = conn
                .query_row(
                    "SELECT COUNT(*) FROM words WHERE deck_id = ?1 AND srs_stage > 0",
                    [&id],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            let today_learned: usize = conn
                .query_row(
                    "SELECT new_count + review_count FROM study_log WHERE study_date = ?1 AND deck_id = ?2",
                    params![today, id],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            decks.push(DeckSummary {
                id,
                name,
                deck_type,
                total_words,
                learned_words,
                daily_goal,
                order,
                today_learned,
            });
        }
    }

    let mistakes = query_study_queue(conn, "", "mistakes")?;
    let srs_mastered: usize = conn
        .query_row("SELECT COUNT(*) FROM words WHERE srs_stage >= 2", [], |r| r.get(0))
        .unwrap_or(0);
    let srs_learning: usize = conn
        .query_row("SELECT COUNT(*) FROM words WHERE srs_stage = 1", [], |r| r.get(0))
        .unwrap_or(0);

    let settings: Value = conn
        .query_row("SELECT val FROM settings WHERE key = 'preferences'", [], |r| r.get::<_, String>(0))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}));

    let size_bytes = compute_dir_size(active_dir);

    Ok(json!({
        "decks": decks,
        "mistakes": mistakes,
        "srsMastered": srs_mastered,
        "srsLearning": srs_learning,
        "settings": settings,
        "storage": {
            "path": active_dir.to_string_lossy(),
            "defaultPath": default_dir.to_string_lossy(),
            "sizeBytes": size_bytes,
        }
    }))
}

pub async fn request(
    package: &Package,
    app: &AppHandle,
    window: &WebviewWindow,
    operation: &str,
    args: Value,
) -> AppResult<Value> {
    if !authorized(package) {
        return Err("当前插件无权访问词库存储引擎".into());
    }
    let service = app.state::<Service>();
    match operation {
        "snapshot" => {
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || app.state::<Service>().snapshot())
                .await
                .map_err(|_| "读取词库状态失败")?
        }
        "queue" => {
            let deck_id = args
                .get("deckId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let mode = args
                .get("mode")
                .and_then(Value::as_str)
                .unwrap_or("plan")
                .to_owned();
            let app = app.clone();
            let list = tauri::async_runtime::spawn_blocking(move || {
                app.state::<Service>().study_queue(&deck_id, &mode)
            })
            .await
            .map_err(|_| "加载学习队列失败")??;
            Ok(json!(list))
        }
        "record" => {
            let word_id = args
                .get("wordId")
                .and_then(Value::as_i64)
                .ok_or("缺少 wordId")?;
            let had_error = args
                .get("hadError")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let peeked = args
                .get("peeked")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                app.state::<Service>().record_word(word_id, had_error, peeked)
            })
            .await
            .map_err(|_| "记录学习结果失败")?
        }
        "update_plan" => {
            let deck_id = args
                .get("deckId")
                .and_then(Value::as_str)
                .ok_or("缺少 deckId")?
                .to_owned();
            let daily_goal = args
                .get("dailyGoal")
                .and_then(Value::as_u64)
                .unwrap_or(30) as u32;
            let order = args
                .get("order")
                .and_then(Value::as_str)
                .unwrap_or("seq")
                .to_owned();
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                app.state::<Service>().update_plan(&deck_id, daily_goal, &order)
            })
            .await
            .map_err(|_| "更新每日学习方案失败")?
        }
        "delete_deck" => {
            let deck_id = args
                .get("deckId")
                .and_then(Value::as_str)
                .ok_or("缺少 deckId")?
                .to_owned();
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                app.state::<Service>().delete_deck(&deck_id)
            })
            .await
            .map_err(|_| "删除词库失败")?
        }
        "clear_mistakes" => {
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || app.state::<Service>().clear_mistakes())
                .await
                .map_err(|_| "清空错词本失败")?
        }
        "save_settings" => {
            let settings = args.get("settings").cloned().unwrap_or_else(|| json!({}));
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                app.state::<Service>().save_settings(&settings)
            })
            .await
            .map_err(|_| "保存设置失败")??;
            Ok(Value::Null)
        }
        "pick_apkg" => {
            let Some(file) = rfd::AsyncFileDialog::new()
                .set_parent(window)
                .set_title("选择 Anki 组卡资源 (.apkg)")
                .add_filter("Anki 组卡包", &["apkg", "colpkg"])
                .pick_file()
                .await
            else {
                return Ok(Value::Null);
            };
            let path = file.path().to_owned();
            let inspection = tauri::async_runtime::spawn_blocking(move || inspect_apkg(&path))
                .await
                .map_err(|_| "解析 .apkg 组卡文件失败")??;
            Ok(json!(inspection))
        }
        "import_apkg" => {
            let input: ImportApkgInput =
                serde_json::from_value(args).map_err(|e| format!("导入参数无效：{e}"))?;
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || app.state::<Service>().import_apkg(input))
                .await
                .map_err(|_| "导入 .apkg 词库失败")?
        }
        "pick_storage_dir" => {
            let current = service.active_data_dir();
            let mut dialog = rfd::AsyncFileDialog::new()
                .set_parent(window)
                .set_title("选择词刻数据存储目录");
            if current.exists() {
                dialog = dialog.set_directory(current);
            }
            let Some(folder) = dialog.pick_folder().await else {
                return Ok(Value::Null);
            };
            Ok(json!(folder.path().to_string_lossy()))
        }
        "set_storage_dir" => {
            let path = args
                .get("path")
                .and_then(Value::as_str)
                .ok_or("缺少存储路径")?
                .to_owned();
            let migrate = args
                .get("migrate")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                app.state::<Service>().relocate_storage(&path, migrate)
            })
            .await
            .map_err(|_| "切换数据存储路径失败")?
        }
        "word_audio" => {
            let deck_id = args
                .get("deckId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let audio_file = args
                .get("audioFile")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let app = app.clone();
            let encoded = tauri::async_runtime::spawn_blocking(move || {
                app.state::<Service>().read_word_audio(&deck_id, &audio_file)
            })
            .await
            .map_err(|_| "读取离线发音失败")??;
            Ok(json!(encoded))
        }
        "word_image" => {
            let deck_id = args
                .get("deckId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let image_file = args
                .get("imageFile")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let app = app.clone();
            let encoded = tauri::async_runtime::spawn_blocking(move || {
                app.state::<Service>().read_word_image(&deck_id, &image_file)
            })
            .await
            .map_err(|_| "读取题图失败")??;
            Ok(json!(encoded))
        }
        _ => Err(format!("不支持的词库操作：{operation}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initializes_srs_records_mistakes_and_relocates_storage() {
        let cfg = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let svc = Service::new(cfg.path().to_path_buf());

        let snap = svc.snapshot().unwrap();
        let decks = snap["decks"].as_array().unwrap();
        assert_eq!(decks.len(), 1);
        assert_eq!(decks[0]["id"], "starter-core");

        let queue = svc.study_queue("starter-core", "plan").unwrap();
        assert!(!queue.is_empty());
        let first_id = queue[0].id;

        // 模拟第一次敲错进入错词本
        let snap = svc.record_word(first_id, true, false).unwrap();
        assert_eq!(snap["mistakes"].as_array().unwrap().len(), 1);

        // 模拟重练敲对移出错词本并推进 SRS
        let snap = svc.record_word(first_id, false, false).unwrap();
        assert_eq!(snap["mistakes"].as_array().unwrap().len(), 0);

        // 测试动态存储目录迁移
        let new_dir = target.path().join("custom-vocab-store");
        let snap = svc
            .relocate_storage(&new_dir.to_string_lossy(), true)
            .unwrap();
        assert_eq!(snap["storage"]["path"], new_dir.to_string_lossy().as_ref());
        assert!(new_dir.join(DB_FILE).is_file());
    }

    #[test]
    fn mixes_previously_mistaken_words_into_new_study_queue_without_duplicates() {
        let cfg = tempfile::tempdir().unwrap();
        let svc = Service::new(cfg.path().to_path_buf());
        let initial = svc.study_queue("starter-core", "plan").unwrap();
        let mistaken_id = initial[0].id;

        // 标记为历史错词，然后推进为未到期 SRS 状态（确保它不是因为到期才出现，而是通过历史错词随机混入）
        let _ = svc.record_word(mistaken_id, true, false).unwrap();
        let _ = svc.record_word(mistaken_id, false, false).unwrap();

        let next_queue = svc.study_queue("starter-core", "plan").unwrap();
        let ids: Vec<i64> = next_queue.iter().map(|w| w.id).collect();
        let occurrences = ids.iter().filter(|&&id| id == mistaken_id).count();
        assert_eq!(occurrences, 1, "历史错词应且仅应随机出现一次");
    }
}
