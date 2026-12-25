//! Electron Backup v2 JSON import/export with legacy ID migration.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Deserializer, Serialize};
use thiserror::Error;

use crate::id::{FileId, LegacyFileRef, migrate_legacy_history, normalize_path_opt};
use crate::model::{
    AppData, ClassStage, DailyLogEntry, HistoryPaths, LibraryItem, PracticeStat, Preset, Settings,
    default_class_stages,
};
use crate::storage::{StorageError, read_json, write_json_atomic};

/// Current backup schema version matching Electron RefFlow v1.2.0.
pub const BACKUP_VERSION: u32 = 2;

const SECS_PER_DAY: u64 = 86_400;
const SECS_PER_HOUR: u64 = 3_600;
const SECS_PER_MINUTE: u64 = 60;
const MAX_SUPPORTED_UNIX_DAYS: u64 = 365_242_500;

fn default_backup_version() -> u32 {
    BACKUP_VERSION
}

fn de_backup_version<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<u32>::deserialize(deserializer)?.unwrap_or(BACKUP_VERSION))
}

fn de_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// Errors produced when exporting, parsing, validating, or reading/writing backups.
#[derive(Debug, Error)]
pub enum BackupError {
    #[error("failed to serialize or parse backup JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("backup storage error: {0}")]
    Storage(#[from] StorageError),
    #[error("unsupported backup version: {0} (expected 1 or {BACKUP_VERSION})")]
    UnsupportedVersion(u32),
}

/// Portable Backup v2 envelope compatible with Electron `RefFlow-backup-YYYY-MM-DD.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupV2 {
    #[serde(
        default = "default_backup_version",
        deserialize_with = "de_backup_version"
    )]
    pub version: u32,
    #[serde(default, deserialize_with = "de_null_default")]
    pub exported_at: String,
    #[serde(default, deserialize_with = "de_null_default")]
    pub library: Vec<LibraryItem>,
    #[serde(default)]
    pub settings: Option<Settings>,
    #[serde(default)]
    pub class_stages: Option<Vec<ClassStage>>,
    #[serde(default, deserialize_with = "de_null_default")]
    pub drawn_history: Vec<FileId>,
    #[serde(default, deserialize_with = "de_null_default")]
    pub history_paths: HistoryPaths,
    #[serde(default, deserialize_with = "de_null_default")]
    pub practice_stats: BTreeMap<FileId, PracticeStat>,
    #[serde(default, deserialize_with = "de_null_default")]
    pub daily_log: BTreeMap<String, DailyLogEntry>,
    #[serde(default, deserialize_with = "de_null_default")]
    pub presets: Vec<Preset>,
}

/// Returns the current UTC timestamp formatted as ISO 8601 (`YYYY-MM-DDTHH:MM:SS.mmmZ`).
#[must_use]
pub fn iso8601_utc_now() -> String {
    format_iso8601_utc(SystemTime::now())
}

fn format_iso8601_utc(time: SystemTime) -> String {
    let duration = time.duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO);
    let total_secs = duration.as_secs();
    let millis = duration.subsec_millis();
    let days = (total_secs / SECS_PER_DAY).min(MAX_SUPPORTED_UNIX_DAYS);
    let secs_of_day = total_secs % SECS_PER_DAY;
    let hour = secs_of_day / SECS_PER_HOUR;
    let minute = (secs_of_day % SECS_PER_HOUR) / SECS_PER_MINUTE;
    let second = secs_of_day % SECS_PER_MINUTE;
    let days_i64 = i64::try_from(days).unwrap_or(0);
    let (year, month, day) = civil_from_days(days_i64);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

/// Howard Hinnant's `civil_from_days`: converts days since 1970-01-01 to `(year, month, day)`.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097).unsigned_abs();
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = i64::try_from(yoe).unwrap_or(0) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (
        year,
        u32::try_from(m).unwrap_or(1),
        u32::try_from(d).unwrap_or(1),
    )
}

fn filter_class_stage_files(stages: &[ClassStage]) -> Vec<ClassStage> {
    stages
        .iter()
        .map(|stage| {
            let mut cloned = stage.clone();
            cloned.stage_files.retain(LibraryItem::has_path);
            cloned
        })
        .collect()
}

fn legacy_refs(items: &[LibraryItem]) -> impl Iterator<Item = LegacyFileRef<'_>> {
    items.iter().filter_map(|item| {
        let path = item.path.as_deref()?;
        Some(LegacyFileRef {
            name: &item.name,
            path,
            size: item.size,
        })
    })
}

fn remap_target<'a>(key: &'a FileId, remaps: &'a BTreeMap<FileId, FileId>) -> Option<&'a FileId> {
    remaps.get(key).filter(|target| *target != key)
}

fn merge_practice_stat(target: &mut PracticeStat, incoming: PracticeStat) {
    target.times = target.times.saturating_add(incoming.times);
    target.last_drawn = target.last_drawn.max(incoming.last_drawn);
    target.rating = target.rating.max(incoming.rating).min(5);
    if target.note.trim().is_empty() && !incoming.note.trim().is_empty() {
        target.note = incoming.note;
    }
}

fn merge_practice_stats(
    raw: BTreeMap<FileId, PracticeStat>,
    remaps: &BTreeMap<FileId, FileId>,
) -> BTreeMap<FileId, PracticeStat> {
    let mut merged = BTreeMap::new();
    let mut remapped = Vec::new();
    for (key, stat) in raw {
        let stat = stat.sanitized();
        if let Some(target) = remap_target(&key, remaps) {
            remapped.push((target.clone(), stat));
        } else {
            merged.insert(key, stat);
        }
    }
    for (target, stat) in remapped {
        match merged.entry(target) {
            Entry::Occupied(mut entry) => merge_practice_stat(entry.get_mut(), stat),
            Entry::Vacant(entry) => {
                entry.insert(stat);
            }
        }
    }
    merged
}

fn merge_history_paths(raw: HistoryPaths, remaps: &BTreeMap<FileId, FileId>) -> HistoryPaths {
    let mut merged = HistoryPaths::new();
    let mut remapped = Vec::new();
    for (key, value) in raw {
        let Some(norm) = normalize_path_opt(Some(&value)) else {
            continue;
        };
        if let Some(target) = remap_target(&key, remaps) {
            remapped.push((target.clone(), norm));
        } else {
            merged.entry(key).or_insert(norm);
        }
    }
    for (target, norm) in remapped {
        merged.entry(target).or_insert(norm);
    }
    merged
}

impl BackupV2 {
    /// Builds a `BackupV2` snapshot from `AppData` with the supplied export timestamp.
    ///
    /// Matches Electron's persistence rules by retaining only items with a local filesystem path
    /// and writing `drawn_history` in sorted order.
    #[must_use]
    pub fn from_app_data(data: &AppData, exported_at: impl Into<String>) -> Self {
        let library = data
            .library
            .iter()
            .filter(|item| item.has_path())
            .cloned()
            .collect();
        let class_stages = filter_class_stage_files(&data.class_stages);
        let presets = data
            .presets
            .iter()
            .map(|preset| {
                let mut cloned = preset.clone();
                cloned.saved_paths.retain(LibraryItem::has_path);
                cloned.class_stages = filter_class_stage_files(&cloned.class_stages);
                cloned
            })
            .collect();
        let drawn_history = data.drawn_history.iter().cloned().collect();

        Self {
            version: BACKUP_VERSION,
            exported_at: exported_at.into(),
            library,
            settings: Some(data.settings.clone()),
            class_stages: Some(class_stages),
            drawn_history,
            history_paths: data.history_paths.clone(),
            practice_stats: data.practice_stats.clone(),
            daily_log: data.daily_log.clone(),
            presets,
        }
    }

    /// Builds a `BackupV2` snapshot stamped with the current UTC time.
    #[must_use]
    pub fn from_app_data_now(data: &AppData) -> Self {
        Self::from_app_data(data, iso8601_utc_now())
    }

    /// Validates, sanitizes, and migrates this backup into an `AppData` instance.
    ///
    /// Accepts schema versions `1` and `2`, rejecting `0` and versions above `BACKUP_VERSION`.
    pub fn into_app_data(self) -> Result<AppData, BackupError> {
        if self.version == 0 || self.version > BACKUP_VERSION {
            return Err(BackupError::UnsupportedVersion(self.version));
        }

        let mut app_data = AppData {
            library: self.library,
            settings: self.settings.unwrap_or_default(),
            class_stages: self
                .class_stages
                .filter(|stages| !stages.is_empty())
                .unwrap_or_else(default_class_stages),
            drawn_history: BTreeSet::new(),
            history_paths: self.history_paths,
            practice_stats: self.practice_stats,
            daily_log: self.daily_log,
            presets: self.presets,
            last_active_preset_id: None,
        }
        .sanitized();

        let raw_drawn = self
            .drawn_history
            .into_iter()
            .filter(|id| !id.trim().is_empty());
        let (mut migrated_drawn, mut remaps) =
            migrate_legacy_history(raw_drawn, legacy_refs(&app_data.library));
        migrated_drawn.retain(|id| !id.is_empty());

        let extra_keys: Vec<FileId> = app_data
            .practice_stats
            .keys()
            .chain(app_data.history_paths.keys())
            .filter(|key| !remaps.contains_key(*key))
            .cloned()
            .collect();
        if !extra_keys.is_empty() {
            let (_, extra_remaps) =
                migrate_legacy_history(extra_keys, legacy_refs(&app_data.library));
            remaps.extend(extra_remaps);
        }

        app_data.drawn_history = migrated_drawn;
        app_data.practice_stats = merge_practice_stats(app_data.practice_stats, &remaps);
        app_data.history_paths = merge_history_paths(app_data.history_paths, &remaps);

        for preset in &mut app_data.presets {
            let source = if preset.saved_paths.is_empty() {
                &app_data.library
            } else {
                &preset.saved_paths
            };
            let raw_local = std::mem::take(&mut preset.local_history);
            let (mut migrated_local, _) = migrate_legacy_history(raw_local, legacy_refs(source));
            migrated_local.retain(|id| !id.is_empty());
            preset.local_history = migrated_local;
        }

        Ok(app_data)
    }
}

/// Serializes `AppData` as a pretty-printed Backup v2 JSON string.
pub fn export_backup_json(data: &AppData) -> Result<String, BackupError> {
    let backup = BackupV2::from_app_data_now(data);
    Ok(serde_json::to_string_pretty(&backup)?)
}

/// Parses and migrates a Backup v2 (or v1) JSON string into `AppData`.
pub fn import_backup_json(raw: &str) -> Result<AppData, BackupError> {
    let trimmed = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let backup: BackupV2 = serde_json::from_str(trimmed)?;
    backup.into_app_data()
}

/// Writes a Backup v2 JSON file atomically via `write_json_atomic`.
pub fn export_backup_file(path: &Path, data: &AppData) -> Result<(), BackupError> {
    let backup = BackupV2::from_app_data_now(data);
    write_json_atomic(path, &backup)?;
    Ok(())
}

/// Reads and migrates a Backup v2 (or v1) JSON file via `read_json`.
pub fn import_backup_file(path: &Path) -> Result<AppData, BackupError> {
    let backup: BackupV2 = read_json(path)?;
    backup.into_app_data()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;
    use crate::model::{FitMode, PlaybackOrder};

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(label: &str) -> std::io::Result<Self> {
            let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or(Duration::ZERO)
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "refflow-backup-test-{label}-{}-{nanos}-{seq}",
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

    fn pathless_item(name: &str) -> LibraryItem {
        LibraryItem {
            name: name.to_string(),
            path: None,
            relative_path: None,
            size: 123,
            last_modified: 0,
            mime_type: "image/png".to_string(),
            group_name: "临时".to_string(),
            id: format!("mem-{name}"),
            is_restored: false,
        }
    }

    fn rich_app_data() -> AppData {
        let mut item1 = LibraryItem::from_path(r"C:\画集\人体\001.jpg");
        item1.size = 2048;
        item1.last_modified = 1_700_000_000_000;
        item1.is_restored = false;

        let mut item2 = LibraryItem::from_path(r"D:\参考图\手部\002.png");
        item2.size = 4096;
        item2.mime_type = "image/png".to_string();

        let id1 = item1.id.clone();
        let id2 = item2.id.clone();
        let removed_id = "path:E:/旧库/风景/099.jpg".to_string();

        let stage_item = LibraryItem::from_path(r"C:\画集\速写\stage_01.jpg");
        let preset_item = LibraryItem::from_path(r"C:\预设\动态\pose_a.jpg");
        let preset_item_id = preset_item.id.clone();

        let settings = Settings {
            duration: 180,
            is_class_mode: true,
            grayscale: true,
            flip_horizontal: true,
            random_flip: true,
            fit_mode: FitMode::Cover,
            count: 20,
            enable_stage_alert: false,
            auto_continue: false,
            break_duration: 15,
            playback_order: PlaybackOrder::Ordered,
            prefer_undrawn: true,
            sound_enabled: false,
            ..Settings::default()
        };

        let class_stages = vec![
            ClassStage {
                duration: 45,
                count: 4,
                stage_files: vec![stage_item.clone(), pathless_item("drop-me.png")],
                folder_name: Some("热身速写".to_string()),
            },
            ClassStage {
                duration: 300,
                count: 2,
                stage_files: Vec::new(),
                folder_name: None,
            },
        ];

        let mut drawn_history = BTreeSet::new();
        drawn_history.insert(id2.clone());
        drawn_history.insert(id1.clone());

        let mut history_paths = HistoryPaths::new();
        history_paths.insert(id1.clone(), "C:/画集/人体/001.jpg".to_string());
        history_paths.insert(removed_id, "E:/旧库/风景/099.jpg".to_string());

        let mut practice_stats = BTreeMap::new();
        practice_stats.insert(
            id1.clone(),
            PracticeStat {
                times: 7,
                last_drawn: 1_700_000_123_456,
                rating: 5,
                note: "肩膀透视需要再练习".to_string(),
            },
        );
        practice_stats.insert(
            id2.clone(),
            PracticeStat {
                times: 2,
                last_drawn: 1_700_000_050_000,
                rating: 4,
                note: "手指结构清晰".to_string(),
            },
        );

        let mut daily_log = BTreeMap::new();
        daily_log.insert(
            "2026-12-24".to_string(),
            DailyLogEntry {
                count: 15,
                seconds: 1200,
            },
        );
        daily_log.insert(
            "2026-12-25".to_string(),
            DailyLogEntry {
                count: 8,
                seconds: 640,
            },
        );

        let mut local_history = BTreeSet::new();
        local_history.insert(preset_item_id);

        let presets = vec![
            Preset {
                id: "preset-global".to_string(),
                name: "全局历史预设".to_string(),
                settings: settings.clone(),
                class_stages: class_stages.clone(),
                use_global_history: true,
                local_history: BTreeSet::new(),
                saved_paths: vec![preset_item.clone(), pathless_item("drop-preset.png")],
            },
            Preset {
                id: "preset-local".to_string(),
                name: "独立历史预设".to_string(),
                settings: Settings::default(),
                class_stages: default_class_stages(),
                use_global_history: false,
                local_history,
                saved_paths: vec![preset_item],
            },
        ];

        AppData {
            library: vec![item1, item2, pathless_item("in-memory.png")],
            settings,
            class_stages,
            drawn_history,
            history_paths,
            practice_stats,
            daily_log,
            presets,
            last_active_preset_id: Some("preset-local".to_string()),
        }
    }

    #[test]
    fn from_app_data_filters_pathless_and_sorts_history() {
        let data = rich_app_data();
        let backup = BackupV2::from_app_data(&data, "2026-12-25T04:00:00.000Z");

        assert_eq!(backup.version, BACKUP_VERSION);
        assert_eq!(backup.exported_at, "2026-12-25T04:00:00.000Z");
        assert_eq!(backup.library.len(), 2);
        assert!(backup.library.iter().all(LibraryItem::has_path));
        assert_eq!(
            backup
                .class_stages
                .as_ref()
                .map(|stages| stages[0].stage_files.len()),
            Some(1)
        );
        assert_eq!(backup.presets[0].saved_paths.len(), 1);
        assert_eq!(backup.presets[0].class_stages[0].stage_files.len(), 1);

        let mut sorted = backup.drawn_history.clone();
        sorted.sort();
        assert_eq!(backup.drawn_history, sorted);
    }

    #[test]
    fn full_round_trip_preserves_all_data() -> Result<(), BackupError> {
        let original = rich_app_data();
        let mut expected = original.clone().sanitized();
        expected.last_active_preset_id = None;

        let json = export_backup_json(&original)?;
        let value: serde_json::Value = serde_json::from_str(&json)?;
        assert_eq!(value["version"], BACKUP_VERSION);
        assert!(
            value["exportedAt"]
                .as_str()
                .is_some_and(|s| s.ends_with('Z'))
        );

        let imported = import_backup_json(&json)?;
        assert_eq!(imported, expected);
        Ok(())
    }

    #[test]
    fn import_electron_v120_quirks_and_chinese_paths() -> Result<(), BackupError> {
        let raw = r#"{
            "version": 1,
            "exportedAt": "2026-05-01T10:20:30.000Z",
            "library": [
                "C:\\画集\\速写\\姿势1.jpg",
                {
                    "path": "D:\\参考图\\\\人体\\002.png",
                    "folder": "动态",
                    "size": "4096"
                },
                {
                    "path": "C:\\art\\hands\\003.webp",
                    "webkitRelativePath": "hands\\003.webp",
                    "size": 1024
                },
                {
                    "name": "no-path.jpg",
                    "size": 500
                }
            ],
            "settings": {
                "duration": "120",
                "count": "10",
                "breakDuration": "8",
                "grayscale": "true"
            },
            "classStages": null,
            "drawnHistory": null,
            "historyPaths": null,
            "practiceStats": null,
            "dailyLog": null,
            "presets": null
        }"#;

        let data = import_backup_json(raw)?;
        assert_eq!(data.library.len(), 3);

        assert_eq!(
            data.library[0].path.as_deref(),
            Some("C:/画集/速写/姿势1.jpg")
        );
        assert_eq!(data.library[0].name, "姿势1.jpg");
        assert_eq!(data.library[0].group_name, "速写");

        assert_eq!(
            data.library[1].path.as_deref(),
            Some("D:/参考图/人体/002.png")
        );
        assert_eq!(data.library[1].name, "002.png");
        assert_eq!(data.library[1].size, 4096);
        assert_eq!(data.library[1].group_name, "动态");

        assert_eq!(
            data.library[2].path.as_deref(),
            Some("C:/art/hands/003.webp")
        );
        assert_eq!(
            data.library[2].relative_path.as_deref(),
            Some("hands/003.webp")
        );
        assert_eq!(data.library[2].size, 1024);
        assert_eq!(data.library[2].group_name, "hands");
        assert_eq!(data.library[2].id, "rel:hands/003.webp");

        assert_eq!(data.settings.duration, 120);
        assert_eq!(data.settings.count, 10);
        assert_eq!(data.settings.break_duration, 8);
        assert!(data.settings.grayscale);
        assert!(data.settings.sound_enabled);
        assert!(data.settings.enable_stage_alert);
        assert!(data.settings.auto_continue);
        assert_eq!(data.class_stages, default_class_stages());
        assert!(data.drawn_history.is_empty());
        assert!(data.history_paths.is_empty());
        assert!(data.practice_stats.is_empty());
        assert!(data.daily_log.is_empty());
        assert!(data.presets.is_empty());
        Ok(())
    }

    #[test]
    fn import_missing_optional_fields_defaults_cleanly() -> Result<(), BackupError> {
        let from_v2 = import_backup_json(r#"{"version": 2}"#)?;
        assert_eq!(from_v2, AppData::default());

        let from_empty = import_backup_json("{}")?;
        assert_eq!(from_empty, AppData::default());

        let from_empty_stages = import_backup_json(r#"{"version": 2, "classStages": []}"#)?;
        assert_eq!(from_empty_stages.class_stages, default_class_stages());
        Ok(())
    }

    #[test]
    fn legacy_id_migration_and_collision_merge() -> Result<(), BackupError> {
        let id1 = "path:C:/画集/人体/001.jpg".to_string();
        let id2 = "path:C:/画集/手部/002.png".to_string();
        let id3 = "path:C:/画集/头像/003.webp".to_string();
        let id4 = "path:C:/画集/表情/004.jpg".to_string();
        let preset_id = "path:C:/预设/专属/a.jpg".to_string();

        let raw = serde_json::json!({
            "version": 2,
            "library": [
                { "path": "C:\\画集\\人体\\001.jpg", "name": "001.jpg", "size": 2048 },
                { "path": "C:\\画集\\手部\\002.png", "name": "002.png", "size": 1024 },
                { "path": "C:\\画集\\头像\\003.webp", "name": "003.webp", "size": 512 },
                { "path": "C:\\画集\\表情\\004.jpg", "name": "004.jpg", "size": 128 }
            ],
            "drawnHistory": [
                "001.jpg-2048",
                "002.png-0",
                "003.webp",
                "unknown-legacy-999"
            ],
            "historyPaths": {
                id1.clone(): "C:\\画集\\人体\\001.jpg",
                "001.jpg-2048": "C:\\旧目录\\001.jpg",
                "002.png-0": "C:\\画集\\手部\\002.png",
                "004.jpg-128": "C:\\画集\\表情\\004.jpg"
            },
            "practiceStats": {
                id1.clone(): { "times": 2, "lastDrawn": 1700000002000_i64, "rating": 3, "note": "" },
                "001.jpg-2048": { "times": 5, "lastDrawn": 1700000005000_i64, "rating": 9, "note": "动态很棒" },
                id2.clone(): { "times": 1, "lastDrawn": 1700000003000_i64, "rating": 4, "note": "保留原备注" },
                "002.png-0": { "times": 4, "lastDrawn": 1700000001000_i64, "rating": 2, "note": "旧备注不应覆盖" },
                "004.jpg-128": { "times": 3, "lastDrawn": 1700000004000_i64, "rating": 5, "note": "仅统计存在" }
            },
            "presets": [
                {
                    "id": "p1",
                    "name": "专属素材预设",
                    "useGlobalHistory": false,
                    "localHistory": ["a.jpg-100"],
                    "savedPaths": [
                        { "path": "C:\\预设\\专属\\a.jpg", "name": "a.jpg", "size": 100 }
                    ]
                },
                {
                    "id": "p2",
                    "name": "回退库预设",
                    "useGlobalHistory": false,
                    "localHistory": ["001.jpg-2048"],
                    "savedPaths": []
                }
            ]
        })
        .to_string();

        let data = import_backup_json(&raw)?;

        assert!(data.drawn_history.contains(&id1));
        assert!(data.drawn_history.contains(&id2));
        assert!(data.drawn_history.contains(&id3));
        assert!(data.drawn_history.contains("unknown-legacy-999"));
        assert!(!data.drawn_history.contains("001.jpg-2048"));
        assert!(!data.drawn_history.contains("002.png-0"));
        assert!(!data.drawn_history.contains("003.webp"));

        assert_eq!(
            data.practice_stats.get(&id1),
            Some(&PracticeStat {
                times: 7,
                last_drawn: 1_700_000_005_000,
                rating: 5,
                note: "动态很棒".to_string(),
            })
        );
        assert_eq!(
            data.practice_stats.get(&id2),
            Some(&PracticeStat {
                times: 5,
                last_drawn: 1_700_000_003_000,
                rating: 4,
                note: "保留原备注".to_string(),
            })
        );
        assert_eq!(
            data.practice_stats.get(&id4),
            Some(&PracticeStat {
                times: 3,
                last_drawn: 1_700_000_004_000,
                rating: 5,
                note: "仅统计存在".to_string(),
            })
        );
        assert!(!data.practice_stats.contains_key("001.jpg-2048"));
        assert!(!data.practice_stats.contains_key("002.png-0"));
        assert!(!data.practice_stats.contains_key("004.jpg-128"));

        assert_eq!(
            data.history_paths.get(&id1).map(String::as_str),
            Some("C:/画集/人体/001.jpg")
        );
        assert_eq!(
            data.history_paths.get(&id2).map(String::as_str),
            Some("C:/画集/手部/002.png")
        );
        assert_eq!(
            data.history_paths.get(&id4).map(String::as_str),
            Some("C:/画集/表情/004.jpg")
        );
        assert!(!data.history_paths.contains_key("001.jpg-2048"));
        assert!(!data.history_paths.contains_key("002.png-0"));
        assert!(!data.history_paths.contains_key("004.jpg-128"));

        assert!(data.presets[0].local_history.contains(&preset_id));
        assert!(!data.presets[0].local_history.contains("a.jpg-100"));
        assert!(data.presets[1].local_history.contains(&id1));
        assert!(!data.presets[1].local_history.contains("001.jpg-2048"));
        Ok(())
    }

    #[test]
    fn rejects_unsupported_backup_versions() {
        for bad in [0_u32, 3, 99] {
            let raw = format!(r#"{{"version": {bad}}}"#);
            let err = import_backup_json(&raw).err();
            assert!(
                matches!(err, Some(BackupError::UnsupportedVersion(v)) if v == bad),
                "expected UnsupportedVersion({bad}), got {err:?}"
            );
        }
    }

    #[test]
    fn import_strips_utf8_bom_and_rejects_invalid_json() -> Result<(), BackupError> {
        let with_bom = "\u{feff}{\"version\": 2}";
        assert_eq!(import_backup_json(with_bom)?, AppData::default());

        let err = import_backup_json("{not json").err();
        assert!(matches!(err, Some(BackupError::Json(_))));
        Ok(())
    }

    #[test]
    fn file_export_and_import_round_trip() -> Result<(), Box<dyn std::error::Error>> {
        let temp = TempDirGuard::new("roundtrip")?;
        let file_path = temp.path().join("RefFlow-backup-2026-12-25.json");
        let original = rich_app_data();
        let mut expected = original.clone().sanitized();
        expected.last_active_preset_id = None;

        export_backup_file(&file_path, &original)?;
        assert!(file_path.is_file());

        let imported = import_backup_file(&file_path)?;
        assert_eq!(imported, expected);
        Ok(())
    }

    #[test]
    fn iso8601_utc_formatting_and_now_sanity() {
        assert_eq!(format_iso8601_utc(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");

        // 2000-02-29T12:34:56.789Z (11,016 days after 1970-01-01)
        let leap =
            UNIX_EPOCH + Duration::new(11_016 * 86_400 + 12 * 3_600 + 34 * 60 + 56, 789_000_000);
        assert_eq!(format_iso8601_utc(leap), "2000-02-29T12:34:56.789Z");

        let now = iso8601_utc_now();
        let bytes = now.as_bytes();
        assert_eq!(bytes.len(), 24, "unexpected timestamp: {now}");
        assert_eq!(bytes[4], b'-');
        assert_eq!(bytes[7], b'-');
        assert_eq!(bytes[10], b'T');
        assert_eq!(bytes[13], b':');
        assert_eq!(bytes[16], b':');
        assert_eq!(bytes[19], b'.');
        assert_eq!(bytes[23], b'Z');
        for idx in [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18, 20, 21, 22] {
            assert!(bytes[idx].is_ascii_digit(), "non-digit at {idx} in {now}");
        }
        let year: u32 = now[..4].parse().unwrap_or(0);
        assert!(year >= 2024, "unexpected year in {now}");
    }
}
