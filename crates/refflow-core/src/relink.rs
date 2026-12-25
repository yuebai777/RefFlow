//! Batch file existence checking, single-pass BFS directory indexing,
//! missing file relinking, and `FileId` migration across [`AppData`].

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::id::{FileId, extract_file_name, extract_folder_label, normalize_path};
use crate::model::{AppData, DEFAULT_FOLDER_LABEL, LibraryItem, PracticeStat};

/// Default maximum subdirectory depth for single-pass BFS indexing (`root` is depth `0`).
pub const DEFAULT_BFS_MAX_DEPTH: usize = 5;

const RESTORED_FILES_LABEL: &str = "Restored Files";

/// Summary returned by [`relink_app_data`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelinkReport {
    /// Number of distinct missing files successfully relinked.
    pub relinked_count: usize,
    /// Number of distinct missing files that remained unresolved.
    pub still_missing_count: usize,
    /// Remapped identifiers (`old_id -> new_id`) applied across [`AppData`].
    pub id_remap: BTreeMap<FileId, FileId>,
}

/// Case-insensitive filename index built via a single iterative BFS pass.
#[derive(Debug, Clone, Default)]
pub struct DirectoryIndex {
    entries: HashMap<String, Vec<PathBuf>>,
    total_files: usize,
}

impl DirectoryIndex {
    /// Returns the total number of indexed files across all filename buckets.
    #[must_use]
    pub fn len(&self) -> usize {
        self.total_files
    }

    /// Returns `true` when no files were indexed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.total_files == 0
    }

    /// Returns all candidate normalized paths matching `file_name` case-insensitively.
    #[must_use]
    pub fn find_candidates(&self, file_name: &str) -> &[PathBuf] {
        let key = file_name.to_lowercase();
        self.entries.get(&key).map_or(&[], Vec::as_slice)
    }
}

fn is_existing_file(path: &Path) -> bool {
    if path.as_os_str().is_empty() || path.to_str().is_some_and(|s| s.trim().is_empty()) {
        return false;
    }
    fs::metadata(path).is_ok_and(|meta| meta.is_file())
}

/// Checks whether each path currently exists as a regular file (empty paths and directories return `false`).
#[must_use]
pub fn check_files_exist<P: AsRef<Path>>(paths: &[P]) -> Vec<bool> {
    paths
        .iter()
        .map(|path| is_existing_file(path.as_ref()))
        .collect()
}

fn is_library_item_missing(item: &LibraryItem) -> bool {
    match item.path.as_deref() {
        Some(path) if !path.trim().is_empty() => !is_existing_file(Path::new(path)),
        _ => true,
    }
}

/// Returns indices of entries in `library` whose path is absent or does not exist as a file.
#[must_use]
pub fn find_missing_library_items(library: &[LibraryItem]) -> Vec<usize> {
    library
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| is_library_item_missing(item).then_some(idx))
        .collect()
}

/// Builds a [`DirectoryIndex`] under `root` using a single-pass iterative BFS.
///
/// Depth `0` is `root` itself; subdirectories are descended only while `depth < max_depth`.
/// Unreadable directories and directory/file symlinks are skipped gracefully to avoid loops.
#[must_use]
pub fn build_directory_index(root: &Path, max_depth: usize) -> DirectoryIndex {
    if !fs::metadata(root).is_ok_and(|meta| meta.is_dir()) {
        return DirectoryIndex::default();
    }

    let mut entries: HashMap<String, Vec<PathBuf>> = HashMap::new();
    let mut total_files: usize = 0;
    let mut queue: VecDeque<(PathBuf, usize)> = VecDeque::new();
    queue.push_back((root.to_path_buf(), 0));

    while let Some((dir, depth)) = queue.pop_front() {
        let Ok(read_dir) = fs::read_dir(&dir) else {
            continue;
        };

        for entry_res in read_dir {
            let Ok(entry) = entry_res else {
                continue;
            };
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }

            let path = entry.path();
            if file_type.is_dir() {
                if depth < max_depth {
                    queue.push_back((path, depth + 1));
                }
            } else if file_type.is_file() {
                let Some(file_name) = path.file_name() else {
                    continue;
                };
                let key = file_name.to_string_lossy().to_lowercase();
                let normalized = PathBuf::from(normalize_path(&path.to_string_lossy()));
                entries.entry(key).or_default().push(normalized);
                total_files += 1;
            }
        }
    }

    for paths in entries.values_mut() {
        paths.sort_by(|a, b| a.to_string_lossy().cmp(&b.to_string_lossy()));
    }

    DirectoryIndex {
        entries,
        total_files,
    }
}

/// Selects the best candidate matching `original_path` from same-filename candidates.
///
/// Priority order:
/// 1. Longest matching trailing path-segment suffix (case-insensitive)
/// 2. Exact-case filename match
/// 3. Shortest normalized path (in Unicode scalar values)
/// 4. Lexicographical order of the normalized path
#[must_use]
pub fn select_best_candidate<'a>(
    original_path: &str,
    candidates: &'a [PathBuf],
) -> Option<&'a Path> {
    if candidates.is_empty() {
        return None;
    }

    let norm_orig = normalize_path(original_path);
    let orig_segs: Vec<&str> = norm_orig.split('/').filter(|s| !s.is_empty()).collect();
    let &orig_name = orig_segs.last()?;
    let orig_segs_lower: Vec<String> = orig_segs.iter().map(|s| s.to_lowercase()).collect();

    candidates
        .iter()
        .min_by_key(|candidate| {
            let cand_norm = normalize_path(&candidate.to_string_lossy());
            let cand_segs: Vec<&str> = cand_norm.split('/').filter(|s| !s.is_empty()).collect();
            let suffix_len = orig_segs_lower
                .iter()
                .rev()
                .zip(cand_segs.iter().rev())
                .take_while(|(a, b)| a.as_str() == b.to_lowercase().as_str())
                .count();
            let exact_name_match = cand_segs.last().copied() == Some(orig_name);
            let char_len = cand_norm.chars().count();
            (
                Reverse(suffix_len),
                Reverse(exact_name_match),
                char_len,
                cand_norm,
            )
        })
        .map(PathBuf::as_path)
}

fn metadata_size_and_mtime_ms(path: &Path) -> Option<(u64, Option<i64>)> {
    let meta = fs::metadata(path).ok()?;
    let size = meta.len();
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|time| match time.duration_since(UNIX_EPOCH) {
            Ok(dur) => i64::try_from(dur.as_millis()).ok(),
            Err(err) => i64::try_from(err.duration().as_millis())
                .ok()
                .and_then(i64::checked_neg),
        });
    Some((size, mtime_ms))
}

fn should_update_group_name(group_name: &str) -> bool {
    let trimmed = group_name.trim();
    trimmed.is_empty() || trimmed == DEFAULT_FOLDER_LABEL || trimmed == RESTORED_FILES_LABEL
}

struct RelinkState {
    relinked_keys: BTreeSet<String>,
    still_missing_keys: BTreeMap<String, FileId>,
    id_remap: BTreeMap<FileId, FileId>,
    unnamed_counter: usize,
}

impl RelinkState {
    fn new() -> Self {
        Self {
            relinked_keys: BTreeSet::new(),
            still_missing_keys: BTreeMap::new(),
            id_remap: BTreeMap::new(),
            unnamed_counter: 0,
        }
    }

    fn dedup_key(&mut self, item: &LibraryItem) -> String {
        if let Some(path) = item.path.as_deref().filter(|s| !s.trim().is_empty()) {
            format!("path:{}", normalize_path(path))
        } else if !item.id.is_empty() {
            format!("id:{}", item.id)
        } else {
            let key = format!("unnamed:{}", self.unnamed_counter);
            self.unnamed_counter += 1;
            key
        }
    }

    fn relink_items(&mut self, items: &mut [LibraryItem], index: &DirectoryIndex) {
        for item in items {
            if !is_library_item_missing(item) {
                continue;
            }

            let dedup_key = self.dedup_key(item);
            let lookup_path = item
                .path
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    item.relative_path
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                })
                .map(normalize_path);

            let Some(lookup_path) = lookup_path else {
                self.still_missing_keys.insert(dedup_key, item.id.clone());
                continue;
            };
            let Some(file_name) = lookup_path.split('/').rev().find(|seg| !seg.is_empty()) else {
                self.still_missing_keys.insert(dedup_key, item.id.clone());
                continue;
            };

            let candidates = index.find_candidates(file_name);
            let Some(matched_path) = select_best_candidate(&lookup_path, candidates) else {
                self.still_missing_keys.insert(dedup_key, item.id.clone());
                continue;
            };

            let new_norm_path = normalize_path(&matched_path.to_string_lossy());
            let new_id = format!("path:{new_norm_path}");
            let old_id = item.id.clone();
            if !old_id.is_empty() && old_id != new_id {
                self.id_remap.insert(old_id, new_id.clone());
            }

            item.path = Some(new_norm_path.clone());
            item.id = new_id;

            let new_name = extract_file_name(&new_norm_path);
            if item.name.trim().is_empty() || item.name.to_lowercase() == new_name.to_lowercase() {
                item.name = new_name;
            }

            if let Some((size, mtime_ms)) = metadata_size_and_mtime_ms(matched_path) {
                item.size = size;
                if let Some(ms) = mtime_ms {
                    item.last_modified = ms;
                }
            }

            if should_update_group_name(&item.group_name) {
                item.group_name =
                    extract_folder_label(Some(&new_norm_path), item.relative_path.as_deref(), None);
            }

            self.relinked_keys.insert(dedup_key);
        }
    }

    fn into_report(self) -> RelinkReport {
        let still_missing_count = self
            .still_missing_keys
            .iter()
            .filter(|(key, id)| {
                !self.relinked_keys.contains(*key)
                    && (id.is_empty() || !self.id_remap.contains_key(*id))
            })
            .count();
        RelinkReport {
            relinked_count: self.relinked_keys.len(),
            still_missing_count,
            id_remap: self.id_remap,
        }
    }
}

/// Scans `search_root` once via BFS (up to `max_depth`), relinks missing items across
/// `library`, `class_stages`, `presets[*].saved_paths`, and `presets[*].class_stages`,
/// and migrates all `FileId` references across `data`.
pub fn relink_app_data(data: &mut AppData, search_root: &Path, max_depth: usize) -> RelinkReport {
    let index = build_directory_index(search_root, max_depth);
    let mut state = RelinkState::new();

    state.relink_items(&mut data.library, &index);
    for stage in &mut data.class_stages {
        state.relink_items(&mut stage.stage_files, &index);
    }
    for preset in &mut data.presets {
        state.relink_items(&mut preset.saved_paths, &index);
        for stage in &mut preset.class_stages {
            state.relink_items(&mut stage.stage_files, &index);
        }
    }

    let report = state.into_report();
    apply_id_remap(data, &report.id_remap);
    report
}

fn remap_id_set(set: &mut BTreeSet<FileId>, active_remap: &BTreeMap<&str, &str>) {
    let old_set = std::mem::take(set);
    for id in old_set {
        if let Some(&new_id) = active_remap.get(id.as_str()) {
            set.insert(new_id.to_string());
        } else {
            set.insert(id);
        }
    }
}

fn merge_practice_stat(existing: &mut PracticeStat, incoming: PracticeStat) {
    existing.times = existing.times.saturating_add(incoming.times);
    existing.last_drawn = existing.last_drawn.max(incoming.last_drawn);
    existing.rating = existing.rating.max(incoming.rating).min(5);
    if existing.note.trim().is_empty() && !incoming.note.trim().is_empty() {
        existing.note = incoming.note;
    }
}

fn remap_item_list(items: &mut [LibraryItem], active_remap: &BTreeMap<&str, &str>) {
    for item in items {
        let Some(&new_id) = active_remap.get(item.id.as_str()) else {
            continue;
        };
        item.id = new_id.to_string();
        if let Some(new_path) = new_id.strip_prefix("path:")
            && !new_path.trim().is_empty()
        {
            let norm = normalize_path(new_path);
            let new_name = extract_file_name(&norm);
            if item.name.trim().is_empty() || item.name.to_lowercase() == new_name.to_lowercase() {
                item.name = new_name;
            }
            if should_update_group_name(&item.group_name) {
                item.group_name =
                    extract_folder_label(Some(&norm), item.relative_path.as_deref(), None);
            }
            item.path = Some(norm);
        }
    }
}

/// Applies an `old_id -> new_id` remap table across all [`AppData`] collections.
///
/// Identity mappings (`old_id == new_id`) and empty keys/values are ignored. Unrelated entries
/// are preserved unchanged. Collisions in `practice_stats` are merged safely with saturating
/// counts, maximum `last_drawn`, maximum clamped `rating` (`0..=5`), and non-empty note
/// preservation.
pub fn apply_id_remap(data: &mut AppData, id_remap: &BTreeMap<FileId, FileId>) {
    let active_remap: BTreeMap<&str, &str> = id_remap
        .iter()
        .filter(|(old, new)| !old.is_empty() && !new.is_empty() && old.as_str() != new.as_str())
        .map(|(old, new)| (old.as_str(), new.as_str()))
        .collect();

    if active_remap.is_empty() {
        return;
    }

    remap_id_set(&mut data.drawn_history, &active_remap);

    // Migrate `history_paths`: keep unremapped entries first, then apply remapped entries.
    let old_history_paths = std::mem::take(&mut data.history_paths);
    let mut remapped_history_paths: Vec<(String, String)> = Vec::new();
    for (id, path) in old_history_paths {
        if let Some(&new_id) = active_remap.get(id.as_str()) {
            remapped_history_paths.push((new_id.to_string(), path));
        } else {
            data.history_paths.insert(id, path);
        }
    }
    for (new_id, old_path) in remapped_history_paths {
        if let Some(raw_new_path) = new_id.strip_prefix("path:")
            && !raw_new_path.trim().is_empty()
        {
            let normalized_new_path = normalize_path(raw_new_path);
            data.history_paths.insert(new_id, normalized_new_path);
        } else {
            data.history_paths.entry(new_id).or_insert(old_path);
        }
    }

    // Migrate `practice_stats` with safe collision merging.
    let old_stats = std::mem::take(&mut data.practice_stats);
    let mut remapped_stats: Vec<(String, PracticeStat)> = Vec::new();
    for (id, stat) in old_stats {
        if let Some(&new_id) = active_remap.get(id.as_str()) {
            remapped_stats.push((new_id.to_string(), stat));
        } else {
            data.practice_stats.insert(id, stat);
        }
    }
    for (new_id, incoming) in remapped_stats {
        if let Some(existing) = data.practice_stats.get_mut(&new_id) {
            merge_practice_stat(existing, incoming);
        } else {
            data.practice_stats.insert(new_id, incoming.sanitized());
        }
    }

    remap_item_list(&mut data.library, &active_remap);
    for stage in &mut data.class_stages {
        remap_item_list(&mut stage.stage_files, &active_remap);
    }
    for preset in &mut data.presets {
        remap_id_set(&mut preset.local_history, &active_remap);
        remap_item_list(&mut preset.saved_paths, &active_remap);
        for stage in &mut preset.class_stages {
            remap_item_list(&mut stage.stage_files, &active_remap);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ClassStage, Preset};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let seq = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let dir =
                std::env::temp_dir().join(format!("{prefix}_{}_{nanos}_{seq}", std::process::id()));
            fs::create_dir_all(&dir).expect("create temp test dir");
            Self { path: dir }
        }

        fn write_file(&self, rel: &str, bytes: &[u8]) -> PathBuf {
            let full = self.path.join(rel);
            if let Some(parent) = full.parent() {
                fs::create_dir_all(parent).expect("create parent dirs");
            }
            fs::write(&full, bytes).expect("write test file");
            full
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn make_item(path: Option<&str>, id: &str, group_name: &str) -> LibraryItem {
        let norm = path.map(normalize_path);
        let name = norm
            .as_deref()
            .map_or_else(|| "image".to_string(), extract_file_name);
        LibraryItem {
            name,
            path: norm,
            relative_path: None,
            size: 10,
            last_modified: 100,
            mime_type: "image/jpeg".to_string(),
            group_name: group_name.to_string(),
            id: id.to_string(),
            is_restored: true,
        }
    }

    #[test]
    fn check_files_exist_handles_file_dir_missing_and_empty() {
        let tmp = TempDir::new("refflow_relink_exists");
        let file = tmp.write_file("a.jpg", b"abc");
        let subdir = tmp.path.join("subdir");
        fs::create_dir_all(&subdir).expect("create subdir");
        let missing = tmp.path.join("does_not_exist.jpg");

        let paths = [
            file.to_string_lossy().into_owned(),
            subdir.to_string_lossy().into_owned(),
            missing.to_string_lossy().into_owned(),
            String::new(),
            "   ".to_string(),
        ];

        assert_eq!(
            check_files_exist(&paths),
            vec![true, false, false, false, false]
        );

        let library = vec![
            make_item(Some(&file.to_string_lossy()), "ok", "poses"),
            make_item(Some(&subdir.to_string_lossy()), "dir", "poses"),
            make_item(Some(&missing.to_string_lossy()), "miss", "poses"),
            make_item(None, "none", "poses"),
        ];
        assert_eq!(find_missing_library_items(&library), vec![1, 2, 3]);
    }

    #[test]
    fn build_directory_index_respects_max_depth() {
        let tmp = TempDir::new("refflow_relink_depth");
        let d0 = tmp.write_file("root.jpg", b"0");
        let d5 = tmp.write_file("d1/d2/d3/d4/d5/Deep.PNG", b"5");
        let _d6 = tmp.write_file("d1/d2/d3/d4/d5/d6/too_deep.jpg", b"6");

        let idx = build_directory_index(&tmp.path, DEFAULT_BFS_MAX_DEPTH);
        assert!(!idx.is_empty());
        assert_eq!(idx.len(), 2);
        assert_eq!(
            idx.find_candidates("ROOT.JPG"),
            &[PathBuf::from(normalize_path(&d0.to_string_lossy()))]
        );
        assert_eq!(
            idx.find_candidates("deep.png"),
            &[PathBuf::from(normalize_path(&d5.to_string_lossy()))]
        );
        assert!(idx.find_candidates("too_deep.jpg").is_empty());

        let shallow = build_directory_index(&tmp.path, 0);
        assert_eq!(shallow.len(), 1);
        assert!(shallow.find_candidates("deep.png").is_empty());

        let missing_idx = build_directory_index(&tmp.path.join("nope"), 5);
        assert!(missing_idx.is_empty());
        assert_eq!(missing_idx.len(), 0);
    }

    #[test]
    fn select_best_candidate_uses_suffix_then_case_then_length_then_lex() {
        let candidates = vec![
            PathBuf::from("E:/new/other/001.jpg"),
            PathBuf::from("E:/new/hands/001.JPG"),
        ];
        assert_eq!(
            select_best_candidate("D:/old/poses/hands/001.jpg", &candidates),
            Some(Path::new("E:/new/hands/001.JPG"))
        );

        let tie_case = vec![
            PathBuf::from("E:/new/hands/001.JPG"),
            PathBuf::from("E:/new/hands/001.jpg"),
        ];
        assert_eq!(
            select_best_candidate("D:/old/poses/hands/001.jpg", &tie_case),
            Some(Path::new("E:/new/hands/001.jpg"))
        );

        let tie_len = vec![
            PathBuf::from("E:/longer/hands/001.jpg"),
            PathBuf::from("E:/a/hands/001.jpg"),
        ];
        assert_eq!(
            select_best_candidate("D:/old/poses/hands/001.jpg", &tie_len),
            Some(Path::new("E:/a/hands/001.jpg"))
        );

        let tie_lex = vec![
            PathBuf::from("E:/b/hands/001.jpg"),
            PathBuf::from("E:/a/hands/001.jpg"),
        ];
        assert_eq!(
            select_best_candidate("D:/old/poses/hands/001.jpg", &tie_lex),
            Some(Path::new("E:/a/hands/001.jpg"))
        );

        assert_eq!(select_best_candidate("D:/old/001.jpg", &[]), None);
        assert_eq!(select_best_candidate("", &candidates), None);
    }

    #[test]
    fn relink_app_data_updates_all_fields_and_merges_stats() {
        let tmp = TempDir::new("refflow_relink_full");
        let new_root = tmp.path.join("新参考图库");
        let moved_hands = tmp.write_file("新参考图库/人体速写/手部/001.jpg", b"hand-image-data");
        let _decoy = tmp.write_file("新参考图库/杂项/001.jpg", b"wrong");
        let moved_land = tmp.write_file("新参考图库/风景/002.png", b"landscape");

        let moved_hands_norm = normalize_path(&moved_hands.to_string_lossy());
        let moved_land_norm = normalize_path(&moved_land.to_string_lossy());
        let new_hands_id = format!("path:{moved_hands_norm}");
        let new_land_id = format!("path:{moved_land_norm}");

        let old_hands_path = "D:/旧盘/人体速写/手部/001.jpg";
        let old_land_path = "D:/旧盘/风景/002.png";
        let old_missing_path = "D:/旧盘/已删除/003.webp";
        let old_hands_id = format!("path:{old_hands_path}");
        let old_land_id = format!("path:{old_land_path}");
        let old_missing_id = format!("path:{old_missing_path}");

        let mut data = AppData {
            library: vec![
                make_item(Some(old_hands_path), &old_hands_id, "Restored Files"),
                make_item(Some(old_land_path), &old_land_id, "我的风景库"),
                make_item(Some(old_missing_path), &old_missing_id, "未分类"),
            ],
            class_stages: vec![ClassStage {
                duration: 30,
                count: 5,
                stage_files: vec![make_item(Some(old_hands_path), &old_hands_id, "未分类")],
                folder_name: Some("手部".to_string()),
            }],
            drawn_history: BTreeSet::from([old_hands_id.clone(), old_missing_id.clone()]),
            history_paths: BTreeMap::from([
                (old_hands_id.clone(), old_hands_path.to_string()),
                (old_missing_id.clone(), old_missing_path.to_string()),
            ]),
            practice_stats: BTreeMap::from([
                // Collides with existing `new_hands_id` entry!
                (
                    old_hands_id.clone(),
                    PracticeStat {
                        times: u32::MAX - 1,
                        last_drawn: 2_000,
                        rating: 9,
                        note: "旧手部备注".to_string(),
                    },
                ),
                (
                    new_hands_id.clone(),
                    PracticeStat {
                        times: 10,
                        last_drawn: 1_500,
                        rating: 2,
                        note: String::new(),
                    },
                ),
                // Collides where existing `new_land_id` already has a non-empty note.
                (
                    old_land_id.clone(),
                    PracticeStat {
                        times: 2,
                        last_drawn: 300,
                        rating: 4,
                        note: String::new(),
                    },
                ),
                (
                    new_land_id.clone(),
                    PracticeStat {
                        times: 3,
                        last_drawn: 500,
                        rating: 3,
                        note: "保留现有备注".to_string(),
                    },
                ),
            ]),
            presets: vec![Preset {
                id: "p1".to_string(),
                name: "手部特训".to_string(),
                settings: Default::default(),
                class_stages: vec![ClassStage {
                    duration: 60,
                    count: 3,
                    stage_files: vec![
                        make_item(Some(old_hands_path), &old_hands_id, "Restored Files"),
                        // Copy lacking path, updated via `apply_id_remap`!
                        make_item(None, &old_land_id, "未分类"),
                    ],
                    folder_name: None,
                }],
                use_global_history: false,
                local_history: BTreeSet::from([old_hands_id.clone(), old_land_id.clone()]),
                saved_paths: vec![make_item(Some(old_land_path), &old_land_id, "我的风景库")],
            }],
            ..Default::default()
        };

        let report = relink_app_data(&mut data, &new_root, DEFAULT_BFS_MAX_DEPTH);

        assert_eq!(report.relinked_count, 2);
        assert_eq!(report.still_missing_count, 1);
        assert_eq!(report.id_remap.get(&old_hands_id), Some(&new_hands_id));
        assert_eq!(report.id_remap.get(&old_land_id), Some(&new_land_id));
        assert!(!report.id_remap.contains_key(&old_missing_id));

        // Library updated (disambiguated `手部/001.jpg` over `杂项/001.jpg`).
        assert_eq!(
            data.library[0].path.as_deref(),
            Some(moved_hands_norm.as_str())
        );
        assert_eq!(data.library[0].id, new_hands_id);
        assert_eq!(data.library[0].size, b"hand-image-data".len() as u64);
        assert!(data.library[0].last_modified > 0);
        assert_eq!(data.library[0].group_name, "手部");

        assert_eq!(
            data.library[1].path.as_deref(),
            Some(moved_land_norm.as_str())
        );
        assert_eq!(data.library[1].id, new_land_id);
        assert_eq!(data.library[1].size, b"landscape".len() as u64);
        assert_eq!(data.library[1].group_name, "我的风景库");

        // Missing item untouched.
        assert_eq!(data.library[2].path.as_deref(), Some(old_missing_path));
        assert_eq!(data.library[2].id, old_missing_id);

        // Class stage updated.
        assert_eq!(data.class_stages[0].stage_files[0].id, new_hands_id);
        assert_eq!(
            data.class_stages[0].stage_files[0].path.as_deref(),
            Some(moved_hands_norm.as_str())
        );
        assert_eq!(data.class_stages[0].stage_files[0].group_name, "手部");

        // History set and history_paths migrated.
        assert!(data.drawn_history.contains(&new_hands_id));
        assert!(!data.drawn_history.contains(&old_hands_id));
        assert!(data.drawn_history.contains(&old_missing_id));

        assert_eq!(
            data.history_paths.get(&new_hands_id),
            Some(&moved_hands_norm)
        );
        assert!(!data.history_paths.contains_key(&old_hands_id));
        assert_eq!(
            data.history_paths.get(&old_missing_id),
            Some(&old_missing_path.to_string())
        );

        // Practice stats merged safely.
        assert!(!data.practice_stats.contains_key(&old_hands_id));
        assert_eq!(
            data.practice_stats.get(&new_hands_id),
            Some(&PracticeStat {
                times: u32::MAX,
                last_drawn: 2_000,
                rating: 5,
                note: "旧手部备注".to_string(),
            })
        );
        assert_eq!(
            data.practice_stats.get(&new_land_id),
            Some(&PracticeStat {
                times: 5,
                last_drawn: 500,
                rating: 4,
                note: "保留现有备注".to_string(),
            })
        );

        // Presets updated (saved_paths, class_stages incl. pathless copy, local_history).
        let preset = &data.presets[0];
        assert_eq!(preset.saved_paths[0].id, new_land_id);
        assert_eq!(
            preset.saved_paths[0].path.as_deref(),
            Some(moved_land_norm.as_str())
        );
        assert_eq!(preset.class_stages[0].stage_files[0].id, new_hands_id);
        assert_eq!(preset.class_stages[0].stage_files[1].id, new_land_id);
        assert_eq!(
            preset.class_stages[0].stage_files[1].path.as_deref(),
            Some(moved_land_norm.as_str())
        );
        assert!(preset.local_history.contains(&new_hands_id));
        assert!(preset.local_history.contains(&new_land_id));
        assert!(!preset.local_history.contains(&old_hands_id));
        assert!(!preset.local_history.contains(&old_land_id));
    }

    #[test]
    fn apply_id_remap_ignores_identity_and_preserves_unrelated() {
        let mut data = AppData {
            library: vec![
                make_item(Some("C:/keep.jpg"), "path:C:/keep.jpg", "keep"),
                make_item(Some("C:/old.jpg"), "rel:old.jpg", "未分类"),
            ],
            drawn_history: BTreeSet::from([
                "path:C:/keep.jpg".to_string(),
                "rel:old.jpg".to_string(),
                "custom-old".to_string(),
            ]),
            history_paths: BTreeMap::from([
                ("path:C:/keep.jpg".to_string(), "C:/keep.jpg".to_string()),
                ("rel:old.jpg".to_string(), "C:/old.jpg".to_string()),
                ("custom-old".to_string(), "C:/custom.jpg".to_string()),
            ]),
            practice_stats: BTreeMap::from([(
                "path:C:/keep.jpg".to_string(),
                PracticeStat {
                    times: 1,
                    last_drawn: 10,
                    rating: 3,
                    note: "keep".to_string(),
                },
            )]),
            ..Default::default()
        };

        let remap = BTreeMap::from([
            (
                "path:C:/keep.jpg".to_string(),
                "path:C:/keep.jpg".to_string(),
            ),
            (String::new(), "path:C:/ignored.jpg".to_string()),
            (
                "rel:old.jpg".to_string(),
                "path:D:/moved/sub/old.jpg".to_string(),
            ),
            ("custom-old".to_string(), "custom-new".to_string()),
        ]);

        apply_id_remap(&mut data, &remap);

        assert_eq!(data.library[0].id, "path:C:/keep.jpg");
        assert_eq!(data.library[1].id, "path:D:/moved/sub/old.jpg");
        assert_eq!(
            data.library[1].path.as_deref(),
            Some("D:/moved/sub/old.jpg")
        );
        assert_eq!(data.library[1].group_name, "sub");

        assert!(data.drawn_history.contains("path:C:/keep.jpg"));
        assert!(data.drawn_history.contains("path:D:/moved/sub/old.jpg"));
        assert!(data.drawn_history.contains("custom-new"));
        assert!(!data.drawn_history.contains("rel:old.jpg"));
        assert!(!data.drawn_history.contains("custom-old"));

        assert_eq!(
            data.history_paths.get("path:C:/keep.jpg"),
            Some(&"C:/keep.jpg".to_string())
        );
        assert_eq!(
            data.history_paths.get("path:D:/moved/sub/old.jpg"),
            Some(&"D:/moved/sub/old.jpg".to_string())
        );
        assert_eq!(
            data.history_paths.get("custom-new"),
            Some(&"C:/custom.jpg".to_string())
        );
        assert_eq!(data.practice_stats["path:C:/keep.jpg"].note, "keep");
    }
}
