//! Deterministic preset dirty-state snapshots for RefFlow.
//!
//! Fixes Electron legacy Bug #9 where `getStableSnapshot` only compared
//! `stageFiles.length` instead of the full sequence of normalized file IDs,
//! missing file swaps and reordering inside class stages and the library.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::model::{
    ClassStage, DEFAULT_DURATION_SECS, FitMode, LibraryItem, PlaybackOrder, Preset, Settings,
    ThemeMode,
};

/// Deterministic normalized snapshot of a single class stage.
///
/// `stage_file_ids` preserves the exact sequence order so replacing or
/// reordering files inside a stage marks the preset dirty (fixing Bug #9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageSnapshot {
    pub duration: u32,
    pub count: u32,
    pub stage_file_ids: Vec<String>,
    pub folder_name: Option<String>,
}

impl StageSnapshot {
    /// Captures a normalized snapshot from a [`ClassStage`].
    ///
    /// Applies the same duration, count, and empty-folder normalization as
    /// [`ClassStage::sanitized`] while retaining pathless items via
    /// [`file_fingerprint`] so in-memory entries remain part of dirty checks.
    #[must_use]
    pub fn from_stage(stage: &ClassStage) -> Self {
        let duration = if stage.duration == 0 {
            DEFAULT_DURATION_SECS
        } else {
            stage.duration
        };
        let count = if stage.count == 0 { 1 } else { stage.count };
        let stage_file_ids = stage.stage_files.iter().map(file_fingerprint).collect();
        let folder_name = stage
            .folder_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string);

        Self {
            duration,
            count,
            stage_file_ids,
            folder_name,
        }
    }
}

/// Deterministic normalized mirror of all 14 [`Settings`] fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSnapshot {
    pub duration: u32,
    pub is_class_mode: bool,
    pub grayscale: bool,
    pub flip_horizontal: bool,
    pub random_flip: bool,
    pub fit_mode: FitMode,
    pub count: u32,
    pub enable_stage_alert: bool,
    pub auto_continue: bool,
    pub break_duration: u32,
    pub playback_order: PlaybackOrder,
    pub prefer_undrawn: bool,
    pub sound_enabled: bool,
    #[serde(default)]
    pub theme_mode: ThemeMode,
}

impl SettingsSnapshot {
    /// Captures a snapshot after clamping values via [`Settings::sanitized`].
    #[must_use]
    pub fn from_settings(settings: &Settings) -> Self {
        let normalized = settings.clone().sanitized();
        Self {
            duration: normalized.duration,
            is_class_mode: normalized.is_class_mode,
            grayscale: normalized.grayscale,
            flip_horizontal: normalized.flip_horizontal,
            random_flip: normalized.random_flip,
            fit_mode: normalized.fit_mode,
            count: normalized.count,
            enable_stage_alert: normalized.enable_stage_alert,
            auto_continue: normalized.auto_continue,
            break_duration: normalized.break_duration,
            playback_order: normalized.playback_order,
            prefer_undrawn: normalized.prefer_undrawn,
            sound_enabled: normalized.sound_enabled,
            theme_mode: normalized.theme_mode,
        }
    }
}

/// Deterministic snapshot representing the editable state of a preset or workspace.
///
/// `file_ids` and each stage's `stage_file_ids` intentionally preserve order so
/// swapping two files or reordering a stage/library marks the preset dirty.
/// `local_history` is sorted and deduplicated because drawn history is set-valued.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetSnapshot {
    pub settings: SettingsSnapshot,
    pub class_stages: Vec<StageSnapshot>,
    pub local_history: Vec<String>,
    pub file_ids: Vec<String>,
}

impl PresetSnapshot {
    /// Captures a deterministic snapshot from live workspace components.
    #[must_use]
    pub fn capture(
        settings: &Settings,
        class_stages: &[ClassStage],
        history: &BTreeSet<String>,
        files: &[LibraryItem],
    ) -> Self {
        let settings = SettingsSnapshot::from_settings(settings);
        let class_stages = class_stages.iter().map(StageSnapshot::from_stage).collect();
        let local_history = history
            .iter()
            .filter(|id| !id.trim().is_empty())
            .cloned()
            .collect();
        let file_ids = files.iter().map(file_fingerprint).collect();

        Self {
            settings,
            class_stages,
            local_history,
            file_ids,
        }
    }

    /// Captures a snapshot for a saved [`Preset`], selecting `global_history`
    /// when `preset.use_global_history` is enabled and `preset.local_history` otherwise.
    #[must_use]
    pub fn capture_for_preset(preset: &Preset, global_history: &BTreeSet<String>) -> Self {
        let history = if preset.use_global_history {
            global_history
        } else {
            &preset.local_history
        };
        Self::capture(
            &preset.settings,
            &preset.class_stages,
            history,
            &preset.saved_paths,
        )
    }

    /// Serializes this snapshot into a deterministic compact JSON string.
    #[must_use]
    pub fn to_stable_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Returns `true` when this snapshot differs from `baseline`.
    #[must_use]
    pub fn is_dirty_against(&self, baseline: &PresetSnapshot) -> bool {
        self != baseline
    }
}

/// Returns `true` if a baseline snapshot exists and differs from `current`.
///
/// Returns `false` when `baseline` is `None`.
#[must_use]
pub fn has_unsaved_changes(baseline: Option<&PresetSnapshot>, current: &PresetSnapshot) -> bool {
    baseline.is_some_and(|base| current.is_dirty_against(base))
}

/// Computes the normalized stable fingerprint for a [`LibraryItem`].
///
/// Delegates to [`LibraryItem::normalized`] so ID precedence consistently
/// follows `explicit_id` -> `rel:` -> `path:` -> `{name}-{size}-{last_modified}`.
#[must_use]
pub fn file_fingerprint(item: &LibraryItem) -> String {
    item.clone().normalized().id
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        DEFAULT_MIME_TYPE, MAX_BREAK_DURATION_SECS, MAX_FIXED_COUNT, MIN_BREAK_DURATION_SECS,
        default_class_stages,
    };

    fn sample_files() -> Vec<LibraryItem> {
        vec![
            LibraryItem::from_path("C:/refs/pose_a.jpg"),
            LibraryItem::from_path("C:/refs/pose_b.jpg"),
            LibraryItem::from_path("C:/refs/pose_c.jpg"),
        ]
    }

    fn sample_stages() -> Vec<ClassStage> {
        vec![
            ClassStage {
                duration: 30,
                count: 5,
                stage_files: vec![
                    LibraryItem::from_path("C:/refs/stage_1.jpg"),
                    LibraryItem::from_path("C:/refs/stage_2.jpg"),
                ],
                folder_name: Some("Gesture".to_string()),
            },
            ClassStage {
                duration: 120,
                count: 3,
                stage_files: vec![LibraryItem::from_path("C:/refs/stage_3.jpg")],
                folder_name: None,
            },
        ]
    }

    fn sample_history() -> BTreeSet<String> {
        ["path:C:/refs/pose_a.jpg", "path:C:/refs/pose_b.jpg"]
            .into_iter()
            .map(String::from)
            .collect()
    }

    #[test]
    fn identical_inputs_produce_equal_snapshots_and_json() {
        let settings = Settings::default();
        let stages = sample_stages();
        let history = sample_history();
        let files = sample_files();

        let snap_a = PresetSnapshot::capture(&settings, &stages, &history, &files);
        let snap_b = PresetSnapshot::capture(&settings, &stages, &history, &files);

        assert_eq!(snap_a, snap_b);
        assert!(!snap_a.is_dirty_against(&snap_b));
        assert!(!has_unsaved_changes(Some(&snap_b), &snap_a));
        assert_eq!(snap_a.to_stable_json(), snap_b.to_stable_json());
    }

    #[test]
    fn snapshot_json_roundtrips_with_camel_case_keys() {
        let snap = PresetSnapshot::capture(
            &Settings::default(),
            &sample_stages(),
            &sample_history(),
            &sample_files(),
        );
        let json = snap.to_stable_json();
        assert!(json.contains("\"classStages\""));
        assert!(json.contains("\"stageFileIds\""));
        assert!(json.contains("\"folderName\""));
        assert!(json.contains("\"localHistory\""));
        assert!(json.contains("\"fileIds\""));
        assert!(json.contains("\"isClassMode\""));
        assert!(json.contains("\"soundEnabled\""));
        assert!(json.contains("\"themeMode\""));

        let decoded: PresetSnapshot = match serde_json::from_str(&json) {
            Ok(value) => value,
            Err(err) => panic!("snapshot JSON should deserialize: {err}"),
        };
        assert_eq!(decoded, snap);
    }

    #[test]
    fn bug_9_replacing_stage_file_with_same_length_marks_dirty() {
        let settings = Settings::default();
        let history = sample_history();
        let files = sample_files();
        let baseline_stages = sample_stages();
        let mut changed_stages = baseline_stages.clone();
        changed_stages[0].stage_files[1] = LibraryItem::from_path("C:/refs/stage_999.jpg");

        assert_eq!(
            baseline_stages[0].stage_files.len(),
            changed_stages[0].stage_files.len()
        );

        let baseline = PresetSnapshot::capture(&settings, &baseline_stages, &history, &files);
        let current = PresetSnapshot::capture(&settings, &changed_stages, &history, &files);

        assert!(current.is_dirty_against(&baseline));
        assert!(has_unsaved_changes(Some(&baseline), &current));
        assert_ne!(current.to_stable_json(), baseline.to_stable_json());
    }

    #[test]
    fn reordering_stage_files_marks_dirty() {
        let settings = Settings::default();
        let history = sample_history();
        let files = sample_files();
        let baseline_stages = sample_stages();
        let mut reordered_stages = baseline_stages.clone();
        reordered_stages[0].stage_files.swap(0, 1);

        let baseline = PresetSnapshot::capture(&settings, &baseline_stages, &history, &files);
        let current = PresetSnapshot::capture(&settings, &reordered_stages, &history, &files);

        assert!(current.is_dirty_against(&baseline));
    }

    #[test]
    fn reordering_global_files_marks_dirty() {
        let settings = Settings::default();
        let stages = sample_stages();
        let history = sample_history();
        let baseline_files = sample_files();
        let mut reordered_files = baseline_files.clone();
        reordered_files.swap(0, 2);

        let baseline = PresetSnapshot::capture(&settings, &stages, &history, &baseline_files);
        let current = PresetSnapshot::capture(&settings, &stages, &history, &reordered_files);

        assert!(current.is_dirty_against(&baseline));
    }

    #[test]
    fn every_settings_field_change_marks_dirty() {
        let stages = sample_stages();
        let history = sample_history();
        let files = sample_files();
        let base_settings = Settings::default();
        let baseline = PresetSnapshot::capture(&base_settings, &stages, &history, &files);

        type SettingsMutation = (&'static str, fn(&mut Settings));
        let mutations: Vec<SettingsMutation> = vec![
            ("duration", |s| s.duration = 90),
            ("is_class_mode", |s| s.is_class_mode = true),
            ("grayscale", |s| s.grayscale = true),
            ("flip_horizontal", |s| s.flip_horizontal = true),
            ("random_flip", |s| s.random_flip = true),
            ("fit_mode", |s| s.fit_mode = FitMode::Cover),
            ("count", |s| s.count = 10),
            ("enable_stage_alert", |s| s.enable_stage_alert = false),
            ("auto_continue", |s| s.auto_continue = false),
            ("break_duration", |s| s.break_duration = 15),
            ("playback_order", |s| {
                s.playback_order = PlaybackOrder::Ordered
            }),
            ("prefer_undrawn", |s| s.prefer_undrawn = true),
            ("sound_enabled", |s| s.sound_enabled = false),
            ("theme_mode", |s| s.theme_mode = ThemeMode::Light),
        ];

        assert_eq!(mutations.len(), 14);

        for (field, mutate) in mutations {
            let mut modified = base_settings.clone();
            mutate(&mut modified);
            let current = PresetSnapshot::capture(&modified, &stages, &history, &files);
            assert!(
                current.is_dirty_against(&baseline),
                "changing Settings::{field} must mark snapshot dirty"
            );
        }
    }

    #[test]
    fn unsanitized_equivalent_settings_normalize_identically() {
        let stages = sample_stages();
        let history = sample_history();
        let files = sample_files();

        let unsanitized = Settings {
            duration: 0,
            break_duration: 0,
            count: 5_000,
            ..Settings::default()
        };
        let canonical = Settings {
            duration: DEFAULT_DURATION_SECS,
            break_duration: MIN_BREAK_DURATION_SECS,
            count: MAX_FIXED_COUNT,
            ..Settings::default()
        };
        let high_break = Settings {
            break_duration: 99,
            ..canonical.clone()
        };
        let clamped_high_break = Settings {
            break_duration: MAX_BREAK_DURATION_SECS,
            ..canonical.clone()
        };

        let snap_unsanitized = PresetSnapshot::capture(&unsanitized, &stages, &history, &files);
        let snap_canonical = PresetSnapshot::capture(&canonical, &stages, &history, &files);
        assert_eq!(snap_unsanitized, snap_canonical);
        assert_eq!(
            snap_unsanitized.to_stable_json(),
            snap_canonical.to_stable_json()
        );

        let snap_high = PresetSnapshot::capture(&high_break, &stages, &history, &files);
        let snap_clamped_high =
            PresetSnapshot::capture(&clamped_high_break, &stages, &history, &files);
        assert_eq!(snap_high, snap_clamped_high);
    }

    #[test]
    fn unsanitized_stage_fields_normalize_consistently() {
        let settings = Settings::default();
        let history = BTreeSet::new();
        let files = Vec::new();

        let raw_stage = vec![ClassStage {
            duration: 0,
            count: 0,
            stage_files: Vec::new(),
            folder_name: Some("   ".to_string()),
        }];
        let clean_stage = vec![ClassStage {
            duration: DEFAULT_DURATION_SECS,
            count: 1,
            stage_files: Vec::new(),
            folder_name: None,
        }];

        let snap_raw = PresetSnapshot::capture(&settings, &raw_stage, &history, &files);
        let snap_clean = PresetSnapshot::capture(&settings, &clean_stage, &history, &files);
        assert_eq!(snap_raw, snap_clean);
    }

    #[test]
    fn local_history_is_order_independent_and_ignores_blank_ids() {
        let settings = Settings::default();
        let stages = sample_stages();
        let files = sample_files();

        let mut h1 = BTreeSet::new();
        h1.insert("id-c".to_string());
        h1.insert("id-a".to_string());
        h1.insert("id-b".to_string());
        h1.insert("   ".to_string());

        let mut h2 = BTreeSet::new();
        h2.insert("id-b".to_string());
        h2.insert("id-c".to_string());
        h2.insert("id-a".to_string());
        h2.insert(String::new());

        let snap1 = PresetSnapshot::capture(&settings, &stages, &h1, &files);
        let snap2 = PresetSnapshot::capture(&settings, &stages, &h2, &files);

        assert_eq!(snap1, snap2);
        assert_eq!(snap1.local_history, vec!["id-a", "id-b", "id-c"]);
        assert_eq!(snap1.to_stable_json(), snap2.to_stable_json());
    }

    #[test]
    fn capture_for_preset_respects_use_global_history() {
        let global_history: BTreeSet<String> = ["global-1", "global-2"]
            .into_iter()
            .map(String::from)
            .collect();
        let local_history: BTreeSet<String> = ["local-1"].into_iter().map(String::from).collect();

        let mut preset = Preset {
            id: "preset-1".to_string(),
            name: "Warmup".to_string(),
            settings: Settings::default(),
            class_stages: default_class_stages(),
            use_global_history: true,
            local_history: local_history.clone(),
            saved_paths: sample_files(),
        };

        let global_snap = PresetSnapshot::capture_for_preset(&preset, &global_history);
        assert_eq!(global_snap.local_history, vec!["global-1", "global-2"]);

        preset.use_global_history = false;
        let local_snap = PresetSnapshot::capture_for_preset(&preset, &global_history);
        assert_eq!(local_snap.local_history, vec!["local-1"]);
        assert!(local_snap.is_dirty_against(&global_snap));
    }

    #[test]
    fn has_unsaved_changes_returns_false_without_baseline() {
        let current = PresetSnapshot::capture(
            &Settings::default(),
            &sample_stages(),
            &sample_history(),
            &sample_files(),
        );
        assert!(!has_unsaved_changes(None, &current));
    }

    #[test]
    fn stage_metadata_and_count_changes_mark_dirty() {
        let settings = Settings::default();
        let history = sample_history();
        let files = sample_files();
        let base_stages = sample_stages();
        let baseline = PresetSnapshot::capture(&settings, &base_stages, &history, &files);

        let mut folder_changed = base_stages.clone();
        folder_changed[0].folder_name = Some("Hands".to_string());
        assert!(
            PresetSnapshot::capture(&settings, &folder_changed, &history, &files)
                .is_dirty_against(&baseline)
        );

        let mut duration_changed = base_stages.clone();
        duration_changed[0].duration = 45;
        assert!(
            PresetSnapshot::capture(&settings, &duration_changed, &history, &files)
                .is_dirty_against(&baseline)
        );

        let mut count_changed = base_stages.clone();
        count_changed[0].count = 8;
        assert!(
            PresetSnapshot::capture(&settings, &count_changed, &history, &files)
                .is_dirty_against(&baseline)
        );

        let mut stage_added = base_stages.clone();
        stage_added.push(ClassStage::default());
        assert!(
            PresetSnapshot::capture(&settings, &stage_added, &history, &files)
                .is_dirty_against(&baseline)
        );

        let mut stage_removed = base_stages.clone();
        stage_removed.pop();
        assert!(
            PresetSnapshot::capture(&settings, &stage_removed, &history, &files)
                .is_dirty_against(&baseline)
        );
    }

    #[test]
    fn chinese_paths_and_windows_backslashes_normalize_equivalently() {
        let win_item = LibraryItem::from_path(r"C:\图\a.jpg");
        let posix_item = LibraryItem::from_path("C:/图/a.jpg");
        assert_eq!(file_fingerprint(&win_item), file_fingerprint(&posix_item));

        let raw_win_item = LibraryItem {
            name: String::new(),
            path: Some(r"C:\图\a.jpg".to_string()),
            relative_path: None,
            size: 0,
            last_modified: 0,
            mime_type: DEFAULT_MIME_TYPE.to_string(),
            group_name: String::new(),
            id: String::new(),
            is_restored: true,
        };
        assert_eq!(
            file_fingerprint(&raw_win_item),
            file_fingerprint(&posix_item)
        );

        let settings = Settings::default();
        let history = BTreeSet::new();
        let win_stage = vec![ClassStage {
            duration: 60,
            count: 2,
            stage_files: vec![win_item.clone()],
            folder_name: Some("人体".to_string()),
        }];
        let posix_stage = vec![ClassStage {
            duration: 60,
            count: 2,
            stage_files: vec![posix_item.clone()],
            folder_name: Some("人体".to_string()),
        }];

        let snap_win = PresetSnapshot::capture(&settings, &win_stage, &history, &[win_item]);
        let snap_posix = PresetSnapshot::capture(&settings, &posix_stage, &history, &[posix_item]);
        assert_eq!(snap_win, snap_posix);
        assert_eq!(snap_win.to_stable_json(), snap_posix.to_stable_json());
    }

    #[test]
    fn pathless_items_retain_deterministic_fingerprints() {
        let item = LibraryItem {
            name: "sketch.png".to_string(),
            path: None,
            relative_path: None,
            size: 2048,
            last_modified: 1_700_000_000,
            mime_type: "image/png".to_string(),
            group_name: String::new(),
            id: String::new(),
            is_restored: false,
        };
        let fp = file_fingerprint(&item);
        assert!(!fp.is_empty());

        let snap = PresetSnapshot::capture(
            &Settings::default(),
            &[ClassStage {
                duration: 60,
                count: 1,
                stage_files: vec![item.clone()],
                folder_name: None,
            }],
            &BTreeSet::new(),
            &[item],
        );
        assert_eq!(snap.class_stages[0].stage_file_ids, vec![fp.clone()]);
        assert_eq!(snap.file_ids, vec![fp]);
    }
}
