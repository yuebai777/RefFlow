//! Pure Rust domain logic for RefFlow (GUI-independent).

pub mod backup;
pub mod electron_migrate;
pub mod id;
pub mod model;
pub mod queue;
pub mod relink;
pub mod scanner;
pub mod snapshot;
pub mod stats;
pub mod storage;
pub mod timer;
pub mod window_state;

pub use backup::{
    BACKUP_VERSION, BackupError, BackupV2, export_backup_file, export_backup_json,
    import_backup_file, import_backup_json, iso8601_utc_now,
};
pub use electron_migrate::{
    ELECTRON_LAST_ACTIVE_PRESET_KEY, ElectronMigrateError, decode_chromium_key,
    decode_chromium_value, default_electron_leveldb_dir, has_electron_leveldb,
    is_app_data_effectively_empty, migrate_from_electron_leveldb, read_electron_leveldb_raw,
};
pub use id::{
    FileId, LegacyFileRef, compute_file_id, compute_thumb_key, extract_file_name,
    extract_folder_label, is_valid_date_key, legacy_id_candidates, migrate_legacy_history,
    normalize_path, normalize_path_opt,
};
pub use model::{
    AppData, ClassStage, DEFAULT_BREAK_DURATION_SECS, DEFAULT_DURATION_SECS, DEFAULT_FOLDER_LABEL,
    DEFAULT_MIME_TYPE, DailyLogEntry, FitMode, HistoryPaths, INFINITE_DURATION_SECS, LibraryItem,
    MAX_BREAK_DURATION_SECS, MAX_FIXED_COUNT, MIN_BREAK_DURATION_SECS, PlaybackOrder, PracticeStat,
    Preset, Settings, ThemeMode, default_class_stages,
};
pub use queue::{
    Rng, SessionItem, build_preferred_pool, build_sequence, estimated_total_seconds,
    find_drawn_indices, generate_session_queue, has_drawn_conflict, insert_queue_item,
    move_queue_item_within_stage, recompute_queue_flags, remove_drawn_from_queue,
    remove_queue_item, replace_with_random_other,
};
pub use relink::{
    DEFAULT_BFS_MAX_DEPTH, DirectoryIndex, RelinkReport, apply_id_remap, build_directory_index,
    check_files_exist, find_missing_library_items, relink_app_data, select_best_candidate,
};
pub use scanner::{
    SUPPORTED_EXTENSIONS, ScanResult, is_supported_image_path, merge_into_library,
    mime_type_for_path, scan_inputs,
};
pub use snapshot::{
    PresetSnapshot, SettingsSnapshot, StageSnapshot, file_fingerprint, has_unsaved_changes,
};
pub use stats::{
    FolderProgress, RecentPracticeItem, StatsSummary, clear_all_practice_records,
    compute_folder_progress, compute_streak, compute_summary, date_key_from_ymd,
    format_duration_human, recent_practice_items, record_daily_seconds, record_practice,
    today_date_key_utc, update_practice_note, update_practice_rating,
};
pub use storage::{
    DEFAULT_DEBOUNCE_DURATION, DebouncedSaver, StorageError, app_data_dir, default_data_path,
    local_cache_dir, read_json, read_json_or_default, remove_file_if_exists, thumbs_cache_dir,
    write_bytes_atomic, write_json_atomic,
};
pub use timer::{Milestone, SessionPhase, SessionTimer, TickResult, TimerUrgency, format_mm_ss};
