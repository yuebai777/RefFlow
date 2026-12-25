//! Practice statistics recording, consecutive-day streak computation, KPI summaries,
//! per-folder completion progress, recently-practiced lookup, rating/note updates,
//! and clear-all helpers.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::id::{
    FileId, extract_file_name, extract_folder_label, is_valid_date_key, normalize_path_opt,
};
use crate::model::{AppData, DailyLogEntry, LibraryItem, PracticeStat};

const SECS_PER_DAY: u64 = 86_400;
const MAX_SUPPORTED_UNIX_DAYS: u64 = 2_932_896; // 9999-12-31

/// Per-folder completion metrics derived from the current library and active history.
#[derive(Debug, Clone, PartialEq)]
pub struct FolderProgress {
    pub folder: String,
    pub drawn: usize,
    pub total: usize,
    pub percent: f32,
}

/// High-level KPI summary shown in the statistics modal.
#[derive(Debug, Clone, PartialEq)]
pub struct StatsSummary {
    pub total_drawn_count: u64,
    pub total_seconds: u64,
    pub streak_days: u32,
    pub library_drawn: usize,
    pub library_total: usize,
    pub completion_rate: f32,
}

/// Resolved entry for the recently-practiced list, covering both in-library and removed items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentPracticeItem {
    pub id: FileId,
    pub name: String,
    pub path: Option<String>,
    pub folder: String,
    pub stat: PracticeStat,
    pub in_library: bool,
}

/// Records a practiced image in `practice_stats`, `daily_log`, `history_paths`, and history sets.
///
/// When `use_global_history` is `false` and `active_preset_id` matches an existing preset,
/// the item ID is recorded in that preset's `local_history`; otherwise it is recorded in
/// `data.drawn_history`. Invalid `today_key` values skip updating `daily_log`, and empty
/// `item.id` values skip per-item maps.
pub fn record_practice(
    data: &mut AppData,
    item: &LibraryItem,
    today_key: &str,
    now_ms: i64,
    use_global_history: bool,
    active_preset_id: Option<&str>,
) {
    if !item.id.is_empty() {
        let stat = data.practice_stats.entry(item.id.clone()).or_default();
        stat.times = stat.times.saturating_add(1);
        stat.last_drawn = now_ms;

        if let Some(norm_path) = normalize_path_opt(item.path.as_deref()) {
            data.history_paths.insert(item.id.clone(), norm_path);
        }

        if !use_global_history
            && let Some(preset_id) = active_preset_id
            && let Some(preset) = data.presets.iter_mut().find(|p| p.id == preset_id)
        {
            preset.local_history.insert(item.id.clone());
        } else {
            data.drawn_history.insert(item.id.clone());
        }
    }

    if is_valid_date_key(today_key) {
        let entry = data.daily_log.entry(today_key.to_string()).or_default();
        entry.count = entry.count.saturating_add(1);
    }
}

/// Adds active practice seconds to `daily_log[today_key]`.
///
/// No-op when `seconds == 0` or `today_key` is not a valid `YYYY-MM-DD` key.
pub fn record_daily_seconds(data: &mut AppData, today_key: &str, seconds: u64) {
    if seconds == 0 || !is_valid_date_key(today_key) {
        return;
    }
    let entry = data.daily_log.entry(today_key.to_string()).or_default();
    entry.seconds = entry.seconds.saturating_add(seconds);
}

/// Updates the 0–5 star rating for `id`, clamping values above `5`.
///
/// No-op when `id` is empty.
pub fn update_practice_rating(data: &mut AppData, id: &str, rating: u8) {
    if id.is_empty() {
        return;
    }
    let stat = data.practice_stats.entry(id.to_string()).or_default();
    stat.rating = rating.min(5);
}

/// Updates the free-form practice note for `id`.
///
/// No-op when `id` is empty.
pub fn update_practice_note(data: &mut AppData, id: &str, note: impl Into<String>) {
    if id.is_empty() {
        return;
    }
    let stat = data.practice_stats.entry(id.to_string()).or_default();
    stat.note = note.into();
}

/// Clears all practice records while keeping library items, settings, and presets intact.
///
/// Also clears `local_history` on every preset whose `use_global_history` is `false`.
pub fn clear_all_practice_records(data: &mut AppData) {
    data.drawn_history.clear();
    data.history_paths.clear();
    data.practice_stats.clear();
    data.daily_log.clear();
    for preset in &mut data.presets {
        if !preset.use_global_history {
            preset.local_history.clear();
        }
    }
}

/// Computes the current consecutive-day practice streak ending today or yesterday.
///
/// A day counts as active when `entry.count > 0 || entry.seconds > 0`. If `today_key` is
/// inactive but yesterday is active, the streak is preserved by counting backwards from
/// yesterday; otherwise `0` is returned. Uses Howard Hinnant's civil-day conversion for
/// exact leap-year and year-boundary arithmetic.
#[must_use]
pub fn compute_streak(daily_log: &BTreeMap<String, DailyLogEntry>, today_key: &str) -> u32 {
    let Some(today_days) = parse_date_key_to_days(today_key) else {
        return 0;
    };

    let start_days = if is_day_active(daily_log, today_key) {
        today_days
    } else if let Some(yesterday_days) = today_days.checked_sub(1)
        && let Some(yesterday_key) = format_days_to_date_key(yesterday_days)
        && is_day_active(daily_log, &yesterday_key)
    {
        yesterday_days
    } else {
        return 0;
    };

    let mut streak: u32 = 0;
    let mut cursor = start_days;
    while let Some(key) = format_days_to_date_key(cursor) {
        if !is_day_active(daily_log, &key) {
            break;
        }
        streak = streak.saturating_add(1);
        let Some(prev) = cursor.checked_sub(1) else {
            break;
        };
        cursor = prev;
    }

    streak
}

/// Computes aggregate KPI statistics for the given `data`, active history set, and date key.
#[must_use]
pub fn compute_summary(
    data: &AppData,
    active_history: &BTreeSet<FileId>,
    today_key: &str,
) -> StatsSummary {
    let (total_drawn_count, total_seconds) =
        data.daily_log
            .values()
            .fold((0u64, 0u64), |(drawn, secs), entry| {
                (
                    drawn.saturating_add(u64::from(entry.count)),
                    secs.saturating_add(entry.seconds),
                )
            });

    let streak_days = compute_streak(&data.daily_log, today_key);
    let library_total = data.library.len();
    let library_drawn = data
        .library
        .iter()
        .filter(|item| active_history.contains(&item.id))
        .count()
        .min(library_total);
    let completion_rate = if library_total == 0 {
        0.0
    } else {
        (library_drawn as f32 / library_total as f32) * 100.0
    };

    StatsSummary {
        total_drawn_count,
        total_seconds,
        streak_days,
        library_drawn,
        library_total,
        completion_rate,
    }
}

/// Computes per-folder completion progress grouped by `item.group_name`.
///
/// Results are sorted descending by `total`, then ascending by `folder`.
#[must_use]
pub fn compute_folder_progress(
    library: &[LibraryItem],
    active_history: &BTreeSet<FileId>,
) -> Vec<FolderProgress> {
    let mut grouped: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for item in library {
        let entry = grouped.entry(item.group_name.as_str()).or_insert((0, 0));
        entry.1 += 1;
        if active_history.contains(&item.id) {
            entry.0 += 1;
        }
    }

    let mut progress: Vec<FolderProgress> = grouped
        .into_iter()
        .map(|(folder, (drawn, total))| {
            let percent = if total == 0 {
                0.0
            } else {
                (drawn as f32 / total as f32) * 100.0
            };
            FolderProgress {
                folder: folder.to_string(),
                drawn,
                total,
                percent,
            }
        })
        .collect();

    progress.sort_by(|a, b| b.total.cmp(&a.total).then_with(|| a.folder.cmp(&b.folder)));
    progress
}

/// Returns all entries in `data.practice_stats` resolved against `data.library` and
/// `data.history_paths`, sorted descending by `last_drawn`, then descending by `times`,
/// then ascending by `id`.
#[must_use]
pub fn recent_practice_items(data: &AppData) -> Vec<RecentPracticeItem> {
    let mut library_by_id: HashMap<&str, &LibraryItem> = HashMap::with_capacity(data.library.len());
    for item in &data.library {
        library_by_id.entry(item.id.as_str()).or_insert(item);
    }

    let mut items: Vec<RecentPracticeItem> = data
        .practice_stats
        .iter()
        .map(|(id, stat)| {
            if let Some(lib_item) = library_by_id.get(id.as_str()) {
                RecentPracticeItem {
                    id: id.clone(),
                    name: lib_item.name.clone(),
                    path: lib_item.path.clone(),
                    folder: lib_item.group_name.clone(),
                    stat: stat.clone(),
                    in_library: true,
                }
            } else {
                let path = data
                    .history_paths
                    .get(id)
                    .and_then(|p| normalize_path_opt(Some(p)));
                let name = path
                    .as_deref()
                    .map_or_else(|| id.clone(), extract_file_name);
                let folder = extract_folder_label(path.as_deref(), None, None);
                RecentPracticeItem {
                    id: id.clone(),
                    name,
                    path,
                    folder,
                    stat: stat.clone(),
                    in_library: false,
                }
            }
        })
        .collect();

    items.sort_by(|a, b| {
        b.stat
            .last_drawn
            .cmp(&a.stat.last_drawn)
            .then_with(|| b.stat.times.cmp(&a.stat.times))
            .then_with(|| a.id.cmp(&b.id))
    });
    items
}

/// Formats a duration in seconds as a compact human-readable string (e.g. `"45s"`, `"12m 05s"`, `"2h 15m"`).
#[must_use]
pub fn format_duration_human(total_secs: u64) -> String {
    if total_secs < 60 {
        format!("{total_secs}s")
    } else if total_secs < 3_600 {
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        format!("{mins}m {secs:02}s")
    } else {
        let hours = total_secs / 3_600;
        let mins = (total_secs % 3_600) / 60;
        format!("{hours}h {mins:02}m")
    }
}

/// Formats `(year, month, day)` as a `YYYY-MM-DD` date key.
#[must_use]
pub fn date_key_from_ymd(year: i32, month: u32, day: u32) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

/// Returns the current UTC date formatted as `YYYY-MM-DD`.
///
/// Used as a platform-independent fallback; desktop UI code can supply a local-time key.
#[must_use]
pub fn today_date_key_utc() -> String {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    let days = (duration.as_secs() / SECS_PER_DAY).min(MAX_SUPPORTED_UNIX_DAYS);
    let days_i64 = i64::try_from(days).unwrap_or(0);
    let (year, month, day) = civil_from_days(days_i64);
    date_key_from_ymd(year, month, day)
}

fn is_day_active(daily_log: &BTreeMap<String, DailyLogEntry>, date_key: &str) -> bool {
    daily_log
        .get(date_key)
        .is_some_and(|entry| entry.count > 0 || entry.seconds > 0)
}

fn parse_date_key_to_days(key: &str) -> Option<i64> {
    if !is_valid_date_key(key) {
        return None;
    }
    let year: i32 = key.get(0..4)?.parse().ok()?;
    let month: u32 = key.get(5..7)?.parse().ok()?;
    let day: u32 = key.get(8..10)?.parse().ok()?;
    let days = days_from_civil(year, month, day);
    if civil_from_days(days) != (year, month, day) {
        return None;
    }
    Some(days)
}

fn format_days_to_date_key(days: i64) -> Option<String> {
    let (year, month, day) = civil_from_days(days);
    if !(0..=9999).contains(&year) {
        return None;
    }
    Some(date_key_from_ymd(year, month, day))
}

/// Howard Hinnant's `days_from_civil`: converts a proleptic Gregorian `(year, month, day)`
/// to days since 1970-01-01.
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let d = i64::from(day);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Howard Hinnant's `civil_from_days`: converts days since 1970-01-01 to `(year, month, day)`.
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097).unsigned_abs();
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = i64::try_from(yoe).unwrap_or(0) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (
        i32::try_from(year).unwrap_or(0),
        u32::try_from(m).unwrap_or(1),
        u32::try_from(d).unwrap_or(1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Preset, Settings, default_class_stages};

    fn make_item(id: &str, name: &str, path: Option<&str>, group: &str) -> LibraryItem {
        LibraryItem {
            name: name.to_string(),
            path: path.map(str::to_string),
            relative_path: None,
            size: 100,
            last_modified: 1_000,
            mime_type: "image/png".to_string(),
            group_name: group.to_string(),
            id: id.to_string(),
            is_restored: false,
        }
    }

    fn make_preset(id: &str, name: &str, use_global_history: bool, history: &[&str]) -> Preset {
        Preset {
            id: id.to_string(),
            name: name.to_string(),
            settings: Settings::default(),
            class_stages: default_class_stages(),
            use_global_history,
            local_history: history.iter().map(|s| (*s).to_string()).collect(),
            saved_paths: Vec::new(),
        }
    }

    fn active_entry(count: u32, seconds: u64) -> DailyLogEntry {
        DailyLogEntry { count, seconds }
    }

    #[test]
    fn compute_streak_covers_today_yesterday_gap_and_zero_entries() {
        let mut log = BTreeMap::new();
        assert_eq!(compute_streak(&log, "2026-05-10"), 0);

        log.insert("2026-05-08".to_string(), active_entry(1, 0));
        log.insert("2026-05-09".to_string(), active_entry(0, 120));
        log.insert("2026-05-10".to_string(), active_entry(3, 45));
        assert_eq!(compute_streak(&log, "2026-05-10"), 3);

        // Zero-activity entry today preserves streak anchored at yesterday.
        log.insert("2026-05-10".to_string(), active_entry(0, 0));
        assert_eq!(compute_streak(&log, "2026-05-10"), 2);

        // Missing today preserves streak anchored at yesterday.
        log.remove("2026-05-10");
        assert_eq!(compute_streak(&log, "2026-05-10"), 2);

        // A 1-day gap before today resets streak to 0.
        log.remove("2026-05-09");
        assert_eq!(compute_streak(&log, "2026-05-10"), 0);

        // A zero-activity entry between two active days breaks the streak.
        log.insert("2026-05-09".to_string(), active_entry(0, 0));
        log.insert("2026-05-10".to_string(), active_entry(2, 0));
        assert_eq!(compute_streak(&log, "2026-05-10"), 1);

        // Invalid date keys safely return 0.
        assert_eq!(compute_streak(&log, "2026-13-01"), 0);
        assert_eq!(compute_streak(&log, "2025-02-29"), 0);
        assert_eq!(compute_streak(&log, "not-a-date"), 0);
    }

    #[test]
    fn compute_streak_handles_leap_year_and_year_boundaries() {
        let mut leap_log = BTreeMap::new();
        leap_log.insert("2024-02-28".to_string(), active_entry(1, 0));
        leap_log.insert("2024-02-29".to_string(), active_entry(2, 0));
        leap_log.insert("2024-03-01".to_string(), active_entry(1, 0));
        assert_eq!(compute_streak(&leap_log, "2024-03-01"), 3);

        // Preserved across leap day when today (2024-03-01) is not yet practiced.
        leap_log.remove("2024-03-01");
        assert_eq!(compute_streak(&leap_log, "2024-03-01"), 2);

        // Non-leap year goes directly from 2025-02-28 to 2025-03-01.
        let mut non_leap_log = BTreeMap::new();
        non_leap_log.insert("2025-02-28".to_string(), active_entry(1, 0));
        non_leap_log.insert("2025-03-01".to_string(), active_entry(1, 0));
        assert_eq!(compute_streak(&non_leap_log, "2025-03-01"), 2);

        // Year boundary 2025-12-31 -> 2026-01-01.
        let mut year_log = BTreeMap::new();
        year_log.insert("2025-12-30".to_string(), active_entry(0, 60));
        year_log.insert("2025-12-31".to_string(), active_entry(4, 0));
        assert_eq!(compute_streak(&year_log, "2026-01-01"), 2);
        year_log.insert("2026-01-01".to_string(), active_entry(1, 0));
        assert_eq!(compute_streak(&year_log, "2026-01-01"), 3);
    }

    #[test]
    fn civil_date_roundtrip_matches_max_supported_days() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(
            u64::try_from(days_from_civil(9999, 12, 31)).ok(),
            Some(MAX_SUPPORTED_UNIX_DAYS)
        );
        assert_eq!(civil_from_days(2_932_896), (9999, 12, 31));
        assert_eq!(date_key_from_ymd(2026, 3, 5), "2026-03-05");
        assert!(is_valid_date_key(&today_date_key_utc()));
    }

    #[test]
    fn record_practice_routes_global_vs_preset_local_history() {
        let mut data = AppData::default();
        data.presets
            .push(make_preset("p-local", "速写专练", false, &[]));
        data.presets
            .push(make_preset("p-global", "日常练习", true, &[]));

        let item1 = make_item(
            "id-1",
            "pose1.png",
            Some(r"C:\Art\\Poses\pose1.png"),
            "Poses",
        );
        let item2 = make_item("id-2", "hand.png", Some("  "), "Hands");

        // Independent preset routes into preset.local_history and normalizes history_paths.
        record_practice(
            &mut data,
            &item1,
            "2026-05-10",
            1_000,
            false,
            Some("p-local"),
        );
        assert!(!data.drawn_history.contains("id-1"));
        assert!(data.presets[0].local_history.contains("id-1"));
        assert_eq!(
            data.history_paths.get("id-1").map(String::as_str),
            Some("C:/Art/Poses/pose1.png")
        );
        assert_eq!(
            data.practice_stats.get("id-1"),
            Some(&PracticeStat {
                times: 1,
                last_drawn: 1_000,
                rating: 0,
                note: String::new(),
            })
        );
        assert_eq!(
            data.daily_log.get("2026-05-10"),
            Some(&DailyLogEntry {
                count: 1,
                seconds: 0
            })
        );

        // Repeat with global history routes into data.drawn_history and increments counters.
        record_practice(
            &mut data,
            &item1,
            "2026-05-10",
            2_500,
            true,
            Some("p-global"),
        );
        assert!(data.drawn_history.contains("id-1"));
        assert!(!data.presets[1].local_history.contains("id-1"));
        assert_eq!(data.practice_stats.get("id-1").map(|s| s.times), Some(2));
        assert_eq!(
            data.practice_stats.get("id-1").map(|s| s.last_drawn),
            Some(2_500)
        );
        assert_eq!(data.daily_log.get("2026-05-10").map(|d| d.count), Some(2));

        // Missing preset ID falls back to global history; blank path is not stored; invalid date skipped.
        record_practice(&mut data, &item2, "bad-date", 3_000, false, Some("missing"));
        assert!(data.drawn_history.contains("id-2"));
        assert!(!data.history_paths.contains_key("id-2"));
        assert!(!data.daily_log.contains_key("bad-date"));

        // Daily seconds helper ignores zero and invalid keys.
        record_daily_seconds(&mut data, "2026-05-10", 0);
        record_daily_seconds(&mut data, "bad-date", 90);
        record_daily_seconds(&mut data, "2026-05-10", 125);
        assert_eq!(
            data.daily_log.get("2026-05-10").map(|d| d.seconds),
            Some(125)
        );
    }

    #[test]
    fn rating_clamps_and_note_preserves_unicode() {
        let mut data = AppData::default();
        update_practice_rating(&mut data, "", 5);
        update_practice_note(&mut data, "", "ignored");
        assert!(data.practice_stats.is_empty());

        update_practice_rating(&mut data, "img-a", 9);
        assert_eq!(data.practice_stats.get("img-a").map(|s| s.rating), Some(5));

        update_practice_rating(&mut data, "img-a", 0);
        assert_eq!(data.practice_stats.get("img-a").map(|s| s.rating), Some(0));

        update_practice_note(&mut data, "img-a", "骨盆透视不错，注意肩线倾斜 ✏️");
        assert_eq!(
            data.practice_stats.get("img-a").map(|s| s.note.as_str()),
            Some("骨盆透视不错，注意肩线倾斜 ✏️")
        );
    }

    #[test]
    fn clear_all_practice_records_preserves_library_settings_and_presets() {
        let mut data = AppData::default();
        data.library
            .push(make_item("id-1", "a.png", Some("C:/a.png"), "Body"));
        data.settings.duration = 90;
        data.last_active_preset_id = Some("p-local".to_string());
        data.drawn_history.insert("id-1".to_string());
        data.history_paths
            .insert("id-1".to_string(), "C:/a.png".to_string());
        data.practice_stats.insert(
            "id-1".to_string(),
            PracticeStat {
                times: 3,
                last_drawn: 999,
                rating: 4,
                note: "good".to_string(),
            },
        );
        data.daily_log
            .insert("2026-05-10".to_string(), active_entry(3, 180));
        data.presets
            .push(make_preset("p-local", "独立历史", false, &["id-1"]));
        data.presets
            .push(make_preset("p-global", "全局历史", true, &["untouched"]));

        clear_all_practice_records(&mut data);

        assert!(data.drawn_history.is_empty());
        assert!(data.history_paths.is_empty());
        assert!(data.practice_stats.is_empty());
        assert!(data.daily_log.is_empty());
        assert!(data.presets[0].local_history.is_empty());
        assert!(data.presets[1].local_history.contains("untouched"));
        assert_eq!(data.library.len(), 1);
        assert_eq!(data.settings.duration, 90);
        assert_eq!(data.presets.len(), 2);
        assert_eq!(data.last_active_preset_id.as_deref(), Some("p-local"));
    }

    #[test]
    fn summary_folder_progress_and_recent_items_work_together() {
        let mut data = AppData::default();
        assert_eq!(
            compute_summary(&data, &BTreeSet::new(), "2026-05-10"),
            StatsSummary {
                total_drawn_count: 0,
                total_seconds: 0,
                streak_days: 0,
                library_drawn: 0,
                library_total: 0,
                completion_rate: 0.0,
            }
        );

        data.library.push(make_item(
            "id-1",
            "a.png",
            Some("C:/Ref/Body/a.png"),
            "Body",
        ));
        data.library.push(make_item(
            "id-2",
            "b.png",
            Some("C:/Ref/Body/b.png"),
            "Body",
        ));
        data.library.push(make_item(
            "id-3",
            "c.png",
            Some("C:/Ref/Hands/c.png"),
            "Hands",
        ));
        data.library.push(make_item(
            "id-4",
            "d.png",
            Some("C:/Ref/Alpha/d.png"),
            "Alpha",
        ));

        data.daily_log
            .insert("2026-05-09".to_string(), active_entry(2, 300));
        data.daily_log
            .insert("2026-05-10".to_string(), active_entry(3, 600));

        let mut active_history = BTreeSet::new();
        active_history.insert("id-1".to_string());
        active_history.insert("id-3".to_string());
        active_history.insert("removed-id".to_string());

        let summary = compute_summary(&data, &active_history, "2026-05-10");
        assert_eq!(summary.total_drawn_count, 5);
        assert_eq!(summary.total_seconds, 900);
        assert_eq!(summary.streak_days, 2);
        assert_eq!(summary.library_drawn, 2);
        assert_eq!(summary.library_total, 4);
        assert!((summary.completion_rate - 50.0).abs() < f32::EPSILON);

        let folders = compute_folder_progress(&data.library, &active_history);
        assert_eq!(folders.len(), 3);
        assert_eq!(folders[0].folder, "Body");
        assert_eq!((folders[0].drawn, folders[0].total), (1, 2));
        assert!((folders[0].percent - 50.0).abs() < f32::EPSILON);
        assert_eq!(folders[1].folder, "Alpha");
        assert_eq!((folders[1].drawn, folders[1].total), (0, 1));
        assert_eq!(folders[2].folder, "Hands");
        assert_eq!((folders[2].drawn, folders[2].total), (1, 1));
        assert!((folders[2].percent - 100.0).abs() < f32::EPSILON);

        data.history_paths.insert(
            "removed-id".to_string(),
            r"D:\OldRef\Portraits\face.jpg".to_string(),
        );
        data.practice_stats.insert(
            "id-1".to_string(),
            PracticeStat {
                times: 1,
                last_drawn: 200,
                rating: 3,
                note: "ok".to_string(),
            },
        );
        data.practice_stats.insert(
            "removed-id".to_string(),
            PracticeStat {
                times: 4,
                last_drawn: 200,
                rating: 5,
                note: "removed".to_string(),
            },
        );
        data.practice_stats.insert(
            "id-3".to_string(),
            PracticeStat {
                times: 2,
                last_drawn: 500,
                rating: 0,
                note: String::new(),
            },
        );
        data.practice_stats.insert(
            "orphan-no-path".to_string(),
            PracticeStat {
                times: 1,
                last_drawn: 100,
                rating: 0,
                note: String::new(),
            },
        );

        let recent = recent_practice_items(&data);
        let ids: Vec<&str> = recent.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["id-3", "removed-id", "id-1", "orphan-no-path"]);

        assert!(recent[0].in_library);
        assert_eq!(recent[0].name, "c.png");
        assert_eq!(recent[0].folder, "Hands");

        assert!(!recent[1].in_library);
        assert_eq!(recent[1].name, "face.jpg");
        assert_eq!(recent[1].folder, "Portraits");
        assert_eq!(
            recent[1].path.as_deref(),
            Some("D:/OldRef/Portraits/face.jpg")
        );

        assert!(!recent[3].in_library);
        assert_eq!(recent[3].name, "orphan-no-path");
        assert_eq!(recent[3].folder, "未分类");
        assert_eq!(recent[3].path, None);
    }

    #[test]
    fn format_duration_human_covers_seconds_minutes_and_hours() {
        assert_eq!(format_duration_human(0), "0s");
        assert_eq!(format_duration_human(45), "45s");
        assert_eq!(format_duration_human(59), "59s");
        assert_eq!(format_duration_human(60), "1m 00s");
        assert_eq!(format_duration_human(725), "12m 05s");
        assert_eq!(format_duration_human(3_599), "59m 59s");
        assert_eq!(format_duration_human(3_600), "1h 00m");
        assert_eq!(format_duration_human(8_100), "2h 15m");
    }
}
