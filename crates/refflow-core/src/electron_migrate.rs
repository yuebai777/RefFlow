//! Read-only migration from legacy Electron v1.2.0 Chromium `Local Storage\leveldb`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusty_leveldb::{DB, LdbIterator, Options};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::backup::{BACKUP_VERSION, BackupError, BackupV2, iso8601_utc_now};
use crate::model::AppData;

/// Optional Electron LocalStorage key recording the last active preset ID.
pub const ELECTRON_LAST_ACTIVE_PRESET_KEY: &str = "refFlow_lastActivePresetId";

const ELECTRON_BACKUP_KEY_MAP: &[(&str, &str)] = &[
    ("refFlow_library_v2", "library"),
    ("refFlow_settings_v2", "settings"),
    ("refFlow_classStages_v2", "classStages"),
    ("refFlow_practiceStats_v2", "practiceStats"),
    ("refFlow_dailyLog_v2", "dailyLog"),
    ("refFlow_drawnHistory", "drawnHistory"),
    ("refFlow_historyPaths", "historyPaths"),
    ("refFlow_presets", "presets"),
];

const ELECTRON_FILE_ORIGIN: &str = "file://";
const CHROMIUM_KEY_PREFIX: u8 = b'_';
const CHROMIUM_ORIGIN_SEPARATOR: u8 = 0x00;
const CHROMIUM_ENCODING_UTF16LE: u8 = 0x00;
const CHROMIUM_ENCODING_LATIN1: u8 = 0x01;

static TEMP_DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Errors produced when reading or migrating legacy Electron LevelDB data.
#[derive(Debug, Error)]
pub enum ElectronMigrateError {
    #[error("Electron LevelDB directory not found: {0}")]
    NotFound(PathBuf),
    #[error("I/O error during Electron LevelDB migration: {0}")]
    Io(#[from] std::io::Error),
    #[error("LevelDB error: {0}")]
    LevelDb(String),
    #[error("failed to parse JSON value for key `{key}`: {source}")]
    Json {
        key: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("failed to validate migrated Backup v2 data: {0}")]
    Backup(#[from] BackupError),
    #[error("no legacy RefFlow keys found in Electron LevelDB")]
    NoRefFlowData,
}

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn create(label: &str) -> std::io::Result<Self> {
        let seq = TEMP_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or(Duration::ZERO)
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "refflow-electron-migrate-{label}-{}-{nanos}-{seq}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Returns the default legacy Electron LevelDB path (`%APPDATA%\RefFlow\Local Storage\leveldb`).
#[must_use]
pub fn default_electron_leveldb_dir() -> PathBuf {
    crate::storage::app_data_dir()
        .join("Local Storage")
        .join("leveldb")
}

/// Returns `true` when `<app_data_dir>/Local Storage/leveldb` exists and is a directory.
#[must_use]
pub fn has_electron_leveldb(app_data_dir: &Path) -> bool {
    app_data_dir.join("Local Storage").join("leveldb").is_dir()
}

/// Returns `true` when `data` holds no library items, history, stats, daily log, or presets.
#[must_use]
pub fn is_app_data_effectively_empty(data: &AppData) -> bool {
    data.library.is_empty()
        && data.drawn_history.is_empty()
        && data.practice_stats.is_empty()
        && data.daily_log.is_empty()
        && data.presets.is_empty()
}

/// Decodes a Chromium LocalStorage string payload prefixed with `0x01` (Latin-1) or `0x00` (UTF-16LE).
#[must_use]
pub fn decode_chromium_value(raw: &[u8]) -> Option<String> {
    let (&tag, payload) = raw.split_first()?;
    decode_tagged_string(tag, payload)
}

/// Decodes a Chromium LocalStorage LevelDB key (`_<origin>\x00<tag><key>`) into `(origin, key)`.
#[must_use]
pub fn decode_chromium_key(raw: &[u8]) -> Option<(String, String)> {
    let without_prefix = raw.strip_prefix(&[CHROMIUM_KEY_PREFIX])?;
    let sep = without_prefix
        .iter()
        .position(|&byte| byte == CHROMIUM_ORIGIN_SEPARATOR)?;
    let origin_bytes = &without_prefix[..sep];
    let rest = &without_prefix[sep + 1..];
    let (&tag, key_bytes) = rest.split_first()?;
    let key = decode_tagged_string(tag, key_bytes)?;
    let origin = String::from_utf8_lossy(origin_bytes).into_owned();
    Some((origin, key))
}

fn decode_tagged_string(tag: u8, payload: &[u8]) -> Option<String> {
    match tag {
        CHROMIUM_ENCODING_LATIN1 => Some(payload.iter().map(|&byte| char::from(byte)).collect()),
        CHROMIUM_ENCODING_UTF16LE => {
            let code_units: Vec<u16> = payload
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&pair| u16::from_le_bytes(pair))
                .collect();
            Some(String::from_utf16_lossy(&code_units))
        }
        _ => None,
    }
}

fn copy_leveldb_dir(src: &Path, dst: &Path) -> Result<(), ElectronMigrateError> {
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let file_name = entry.file_name();
        if file_name
            .to_str()
            .is_some_and(|name| name.eq_ignore_ascii_case("LOCK"))
        {
            continue;
        }
        if !entry.file_type()?.is_file() {
            continue;
        }
        std::fs::copy(entry.path(), dst.join(file_name))?;
    }
    Ok(())
}

/// Copies `leveldb_dir` into a temporary directory (skipping `LOCK`) and reads all LocalStorage entries.
///
/// The original directory is never opened by LevelDB, preventing mutations to `LOCK`, `LOG`, or `CURRENT`.
pub fn read_electron_leveldb_raw(
    leveldb_dir: &Path,
) -> Result<BTreeMap<String, String>, ElectronMigrateError> {
    if !leveldb_dir.is_dir() {
        return Err(ElectronMigrateError::NotFound(leveldb_dir.to_path_buf()));
    }

    let tmp_dir = TempDirGuard::create("copy")?;
    copy_leveldb_dir(leveldb_dir, tmp_dir.path())?;

    let options = Options {
        create_if_missing: false,
        ..Options::default()
    };
    let mut db = DB::open(tmp_dir.path(), options)
        .map_err(|status| ElectronMigrateError::LevelDb(status.err))?;

    let mut entries: BTreeMap<String, String> = BTreeMap::new();
    let mut iter = db
        .new_iter()
        .map_err(|status| ElectronMigrateError::LevelDb(status.err))?;

    while iter.advance() {
        let Some((raw_key, raw_value)) = iter.current() else {
            continue;
        };
        let Some((origin, key)) = decode_chromium_key(&raw_key) else {
            continue;
        };
        let value = if raw_value.is_empty() {
            String::new()
        } else if let Some(decoded) = decode_chromium_value(&raw_value) {
            decoded
        } else {
            continue;
        };

        if origin == ELECTRON_FILE_ORIGIN {
            entries.insert(key, value);
        } else {
            entries.entry(key).or_insert(value);
        }
    }

    drop(iter);
    let _ = db.close();
    drop(db);
    drop(tmp_dir);

    Ok(entries)
}

/// Reads legacy Electron `refFlow_*` keys from a temporary copy of `leveldb_dir` and migrates them to `AppData`.
pub fn migrate_from_electron_leveldb(leveldb_dir: &Path) -> Result<AppData, ElectronMigrateError> {
    let raw_entries = read_electron_leveldb_raw(leveldb_dir)?;
    let mut envelope = Map::new();
    envelope.insert("version".to_string(), Value::from(BACKUP_VERSION));
    envelope.insert("exportedAt".to_string(), Value::String(iso8601_utc_now()));

    let mut found_any = false;
    for &(ls_key, backup_field) in ELECTRON_BACKUP_KEY_MAP {
        let Some(raw_value) = raw_entries.get(ls_key) else {
            continue;
        };
        let trimmed = raw_value.strip_prefix('\u{feff}').unwrap_or(raw_value);
        if trimmed.trim().is_empty() {
            continue;
        }
        let parsed: Value =
            serde_json::from_str(trimmed).map_err(|source| ElectronMigrateError::Json {
                key: ls_key.to_string(),
                source,
            })?;
        envelope.insert(backup_field.to_string(), parsed);
        found_any = true;
    }

    if !found_any && !raw_entries.contains_key(ELECTRON_LAST_ACTIVE_PRESET_KEY) {
        return Err(ElectronMigrateError::NoRefFlowData);
    }

    let backup: BackupV2 =
        serde_json::from_value(Value::Object(envelope)).map_err(BackupError::from)?;
    let app_data = backup.into_app_data()?;
    Ok(app_data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FitMode, LibraryItem, PlaybackOrder, PracticeStat, Settings};

    fn encode_latin1_payload(text: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(1 + text.len());
        out.push(CHROMIUM_ENCODING_LATIN1);
        out.extend(
            text.chars()
                .map(|ch| u8::try_from(ch as u32).unwrap_or(b'?')),
        );
        out
    }

    fn encode_utf16le_payload(text: &str) -> Vec<u8> {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let mut out = Vec::with_capacity(1 + utf16.len() * 2);
        out.push(CHROMIUM_ENCODING_UTF16LE);
        for unit in utf16 {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out
    }

    fn encode_chromium_key_bytes(origin: &str, key: &str, utf16: bool) -> Vec<u8> {
        let mut out = Vec::with_capacity(2 + origin.len() + key.len() * 2);
        out.push(CHROMIUM_KEY_PREFIX);
        out.extend_from_slice(origin.as_bytes());
        out.push(CHROMIUM_ORIGIN_SEPARATOR);
        if utf16 {
            out.extend(encode_utf16le_payload(key));
        } else {
            out.extend(encode_latin1_payload(key));
        }
        out
    }

    #[test]
    fn decode_chromium_key_and_value_latin1() {
        let raw_key = encode_chromium_key_bytes("file://", "refFlow_settings_v2", false);
        assert_eq!(
            decode_chromium_key(&raw_key),
            Some(("file://".to_string(), "refFlow_settings_v2".to_string()))
        );

        let mut latin1_bytes = vec![CHROMIUM_ENCODING_LATIN1];
        latin1_bytes.extend_from_slice(b"caf\xe9");
        assert_eq!(
            decode_chromium_value(&latin1_bytes),
            Some("café".to_string())
        );

        assert_eq!(decode_chromium_key(b"META:file://"), None);
        assert_eq!(decode_chromium_key(b"VERSION"), None);
        assert_eq!(decode_chromium_key(b"_file://\x00\x09bad"), None);
        assert_eq!(decode_chromium_value(b""), None);
        assert_eq!(decode_chromium_value(b"\x02unknown"), None);
    }

    #[test]
    fn decode_chromium_key_and_value_utf16le_chinese() {
        let raw_key = encode_chromium_key_bytes("file://", "refFlow_备注_测试", true);
        assert_eq!(
            decode_chromium_key(&raw_key),
            Some(("file://".to_string(), "refFlow_备注_测试".to_string()))
        );

        let payload = r#"{"note":"人体速写·肩膀透视🎨"}"#;
        let encoded = encode_utf16le_payload(payload);
        assert_eq!(decode_chromium_value(&encoded), Some(payload.to_string()));
    }

    #[test]
    fn is_app_data_effectively_empty_checks_core_collections() {
        let mut data = AppData::default();
        assert!(is_app_data_effectively_empty(&data));

        data.library.push(LibraryItem::from_path(r"C:\art\a.jpg"));
        assert!(!is_app_data_effectively_empty(&data));
    }

    #[test]
    fn synthetic_leveldb_round_trip_migrates_all_nine_keys()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = TempDirGuard::create("synthetic-db")?;
        let db_path = tmp.path();

        let library_json = serde_json::json!([
            {
                "path": r"C:\画集\人体\001.jpg",
                "name": "001.jpg",
                "size": 2048,
                "folder": "人体"
            },
            {
                "path": r"D:\参考图\手部\002.png",
                "name": "002.png",
                "size": 4096,
                "folder": "手部"
            }
        ])
        .to_string();

        let settings_json = serde_json::json!({
            "duration": 180,
            "isClassMode": true,
            "grayscale": true,
            "flipHorizontal": false,
            "randomFlip": true,
            "fitMode": "cover",
            "count": 12,
            "enableStageAlert": false,
            "autoContinue": true,
            "breakDuration": 15,
            "playbackOrder": "ordered",
            "preferUndrawn": true,
            "soundEnabled": false
        })
        .to_string();

        let class_stages_json = serde_json::json!([
            {
                "duration": 60,
                "count": 5,
                "stageFiles": [],
                "folderName": "热身速写"
            }
        ])
        .to_string();

        let id1 = "path:C:/画集/人体/001.jpg";
        let practice_stats_json = serde_json::json!({
            "001.jpg-2048": {
                "times": 4,
                "lastDrawn": 1700000000000_i64,
                "rating": 5,
                "note": "动态线流畅"
            }
        })
        .to_string();

        let daily_log_json = serde_json::json!({
            "2026-12-24": { "count": 9, "seconds": 900 }
        })
        .to_string();

        let drawn_history_json = serde_json::json!(["001.jpg-2048"]).to_string();

        let history_paths_json = serde_json::json!({
            "001.jpg-2048": r"C:\画集\人体\001.jpg"
        })
        .to_string();

        let presets_json = serde_json::json!([
            {
                "id": "preset-1",
                "name": "人物动态训练",
                "useGlobalHistory": false,
                "localHistory": ["001.jpg-2048"],
                "savedPaths": [
                    { "path": r"C:\画集\人体\001.jpg", "name": "001.jpg", "size": 2048 }
                ]
            }
        ])
        .to_string();

        {
            let mut db = DB::open(db_path, Options::default())
                .map_err(|status| format!("open db failed: {}", status.err))?;

            // Non-file:// origin should lose to file:// when both define the same key.
            db.put(
                &encode_chromium_key_bytes("http://localhost:8080", "refFlow_settings_v2", false),
                &encode_latin1_payload(r#"{"duration": 999}"#),
            )
            .map_err(|status| format!("put failed: {}", status.err))?;

            // Metadata records that must be ignored cleanly.
            db.put(b"VERSION", b"1")
                .map_err(|status| format!("put failed: {}", status.err))?;
            db.put(b"META:file://", b"\x08\x01")
                .map_err(|status| format!("put failed: {}", status.err))?;

            let records: &[(&str, &str, bool)] = &[
                ("refFlow_library_v2", &library_json, true),
                ("refFlow_settings_v2", &settings_json, false),
                ("refFlow_classStages_v2", &class_stages_json, true),
                ("refFlow_practiceStats_v2", &practice_stats_json, true),
                ("refFlow_dailyLog_v2", &daily_log_json, false),
                ("refFlow_drawnHistory", &drawn_history_json, false),
                ("refFlow_historyPaths", &history_paths_json, true),
                ("refFlow_presets", &presets_json, true),
                (ELECTRON_LAST_ACTIVE_PRESET_KEY, "preset-1", false),
            ];
            for &(key, val, utf16_val) in records {
                let encoded_val = if utf16_val {
                    encode_utf16le_payload(val)
                } else {
                    encode_latin1_payload(val)
                };
                db.put(
                    &encode_chromium_key_bytes("file://", key, false),
                    &encoded_val,
                )
                .map_err(|status| format!("put failed: {}", status.err))?;
            }
            db.flush()
                .map_err(|status| format!("flush failed: {}", status.err))?;
            db.close()
                .map_err(|status| format!("close failed: {}", status.err))?;
        }

        let original_entries: Vec<_> = std::fs::read_dir(db_path)?
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let meta = entry.metadata().ok()?;
                Some((entry.file_name(), meta.len(), meta.modified().ok()))
            })
            .collect();

        let migrated = migrate_from_electron_leveldb(db_path)?;
        assert_eq!(migrated.library.len(), 2);
        assert_eq!(migrated.library[0].id, id1);
        assert_eq!(migrated.library[0].group_name, "人体");
        assert_eq!(
            migrated.settings,
            Settings {
                duration: 180,
                is_class_mode: true,
                grayscale: true,
                flip_horizontal: false,
                random_flip: true,
                fit_mode: FitMode::Cover,
                count: 12,
                enable_stage_alert: false,
                auto_continue: true,
                break_duration: 15,
                playback_order: PlaybackOrder::Ordered,
                prefer_undrawn: true,
                sound_enabled: false,
                ..Settings::default()
            }
        );
        assert_eq!(migrated.class_stages.len(), 1);
        assert_eq!(
            migrated.class_stages[0].folder_name.as_deref(),
            Some("热身速写")
        );
        assert!(migrated.drawn_history.contains(id1));
        assert!(!migrated.drawn_history.contains("001.jpg-2048"));
        assert_eq!(
            migrated.history_paths.get(id1).map(String::as_str),
            Some("C:/画集/人体/001.jpg")
        );
        assert_eq!(
            migrated.practice_stats.get(id1),
            Some(&PracticeStat {
                times: 4,
                last_drawn: 1_700_000_000_000,
                rating: 5,
                note: "动态线流畅".to_string(),
            })
        );
        assert_eq!(
            migrated.daily_log.get("2026-12-24").map(|d| d.seconds),
            Some(900)
        );
        assert_eq!(migrated.presets.len(), 1);
        assert_eq!(migrated.presets[0].name, "人物动态训练");
        assert!(migrated.presets[0].local_history.contains(id1));
        assert_eq!(migrated.last_active_preset_id, None);

        // Verify original directory entries and metadata weren't modified by opening a copy.
        let after_entries: Vec<_> = std::fs::read_dir(db_path)?
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let meta = entry.metadata().ok()?;
                Some((entry.file_name(), meta.len(), meta.modified().ok()))
            })
            .collect();
        assert_eq!(original_entries, after_entries);
        Ok(())
    }

    #[test]
    fn missing_and_empty_leveldb_return_expected_errors() -> Result<(), Box<dyn std::error::Error>>
    {
        let missing = std::env::temp_dir().join("refflow-nonexistent-leveldb-dir-check");
        assert!(!has_electron_leveldb(&missing));
        assert!(matches!(
            migrate_from_electron_leveldb(&missing),
            Err(ElectronMigrateError::NotFound(_))
        ));

        let fake_app_data = TempDirGuard::create("has-ldb")?;
        let leveldb_dir = fake_app_data.path().join("Local Storage").join("leveldb");
        std::fs::create_dir_all(&leveldb_dir)?;
        assert!(has_electron_leveldb(fake_app_data.path()));

        {
            let mut db = DB::open(&leveldb_dir, Options::default())
                .map_err(|status| format!("open db failed: {}", status.err))?;
            db.put(b"VERSION", b"1")
                .map_err(|status| format!("put failed: {}", status.err))?;
            db.close()
                .map_err(|status| format!("close failed: {}", status.err))?;
        }
        assert!(matches!(
            migrate_from_electron_leveldb(&leveldb_dir),
            Err(ElectronMigrateError::NoRefFlowData)
        ));
        Ok(())
    }
}
