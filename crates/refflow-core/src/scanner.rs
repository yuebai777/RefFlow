//! Supported image format detection, recursive directory scanning,
//! deduplication, and `LibraryItem` construction.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::id::{compute_file_id, extract_file_name, extract_folder_label, normalize_path};
use crate::model::{DEFAULT_MIME_TYPE, LibraryItem};

/// Supported reference image file extensions (lowercase, without leading dot).
pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "gif", "webp", "bmp", "avif", "svg", "tif", "tiff",
];

/// Outcome of scanning a batch of user-supplied files and folders.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ScanResult {
    /// Newly discovered image items in deterministic order, deduplicated by path.
    pub items: Vec<LibraryItem>,
    /// Number of inputs or directory entries skipped due to I/O errors,
    /// missing targets, broken symlinks, or permission failures.
    pub skipped_count: usize,
}

/// Returns `true` if `path` has a supported image extension (case-insensitive).
#[must_use]
pub fn is_supported_image_path(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
        return false;
    };
    SUPPORTED_EXTENSIONS
        .iter()
        .any(|allowed| ext.eq_ignore_ascii_case(allowed))
}

/// Returns the MIME type corresponding to `path`'s extension, falling back to
/// [`DEFAULT_MIME_TYPE`].
#[must_use]
pub fn mime_type_for_path(path: &Path) -> &'static str {
    let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
        return DEFAULT_MIME_TYPE;
    };
    if ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg") {
        "image/jpeg"
    } else if ext.eq_ignore_ascii_case("png") {
        "image/png"
    } else if ext.eq_ignore_ascii_case("gif") {
        "image/gif"
    } else if ext.eq_ignore_ascii_case("webp") {
        "image/webp"
    } else if ext.eq_ignore_ascii_case("bmp") {
        "image/bmp"
    } else if ext.eq_ignore_ascii_case("avif") {
        "image/avif"
    } else if ext.eq_ignore_ascii_case("svg") {
        "image/svg+xml"
    } else if ext.eq_ignore_ascii_case("tif") || ext.eq_ignore_ascii_case("tiff") {
        "image/tiff"
    } else {
        DEFAULT_MIME_TYPE
    }
}

/// Scans a mixed batch of file and directory paths into deduplicated [`LibraryItem`]s.
///
/// Directories are traversed recursively in deterministic lexicographical order
/// (case-insensitive primary, exact tiebreak), with canonical directory tracking
/// to avoid infinite symlink loops. Unreadable entries, missing paths, and broken
/// symlinks are skipped gracefully and counted in [`ScanResult::skipped_count`].
#[must_use]
pub fn scan_inputs<P: AsRef<Path>>(inputs: &[P]) -> ScanResult {
    let mut result = ScanResult::default();
    let mut seen_paths: HashSet<String> = HashSet::new();
    let mut visited_dirs: HashSet<PathBuf> = HashSet::new();

    for input in inputs {
        let path = input.as_ref();
        let Ok(metadata) = fs::metadata(path) else {
            result.skipped_count += 1;
            continue;
        };

        if metadata.is_dir() {
            let Ok(canonical) = fs::canonicalize(path) else {
                result.skipped_count += 1;
                continue;
            };
            let rel_prefix = root_dir_name(path).or_else(|| root_dir_name(&canonical));
            scan_dir(
                path,
                canonical,
                rel_prefix.as_deref(),
                &mut visited_dirs,
                &mut seen_paths,
                &mut result,
            );
        } else if metadata.is_file() {
            record_file(path, &metadata, None, &mut seen_paths, &mut result);
        } else {
            result.skipped_count += 1;
        }
    }

    result
}

/// Appends items from `incoming` whose normalized path (when [`LibraryItem::has_path`])
/// and non-empty `id` are not already present in `existing` (or earlier in `incoming`).
///
/// On Windows, path deduplication is case-insensitive. Returns the number of newly
/// appended items.
pub fn merge_into_library(existing: &mut Vec<LibraryItem>, incoming: Vec<LibraryItem>) -> usize {
    let mut seen_paths: HashSet<String> = HashSet::with_capacity(existing.len());
    let mut seen_ids: HashSet<String> = HashSet::with_capacity(existing.len());

    for item in &*existing {
        if item.has_path()
            && let Some(raw_path) = item.path.as_deref()
        {
            seen_paths.insert(dedup_key(&normalize_path(raw_path)));
        }
        if !item.id.trim().is_empty() {
            seen_ids.insert(item.id.clone());
        }
    }

    let mut added = 0;
    for item in incoming {
        let path_key = if item.has_path() {
            item.path
                .as_deref()
                .map(|raw_path| dedup_key(&normalize_path(raw_path)))
        } else {
            None
        };

        let path_exists = path_key.as_deref().is_some_and(|k| seen_paths.contains(k));
        let id_exists = !item.id.trim().is_empty() && seen_ids.contains(&item.id);
        if path_exists || id_exists {
            continue;
        }

        if let Some(key) = path_key {
            seen_paths.insert(key);
        }
        if !item.id.trim().is_empty() {
            seen_ids.insert(item.id.clone());
        }
        existing.push(item);
        added += 1;
    }

    added
}

fn scan_dir(
    dir: &Path,
    canonical: PathBuf,
    rel_prefix: Option<&str>,
    visited_dirs: &mut HashSet<PathBuf>,
    seen_paths: &mut HashSet<String>,
    result: &mut ScanResult,
) {
    if !visited_dirs.insert(canonical) {
        return;
    }

    let Ok(read_dir) = fs::read_dir(dir) else {
        result.skipped_count += 1;
        return;
    };

    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    for entry_res in read_dir {
        let Ok(entry) = entry_res else {
            result.skipped_count += 1;
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        entries.push((name, entry.path()));
    }

    entries.sort_by(|(a_name, _), (b_name, _)| {
        a_name
            .to_lowercase()
            .cmp(&b_name.to_lowercase())
            .then_with(|| a_name.cmp(b_name))
    });

    for (entry_name, entry_path) in entries {
        let Ok(metadata) = fs::metadata(&entry_path) else {
            result.skipped_count += 1;
            continue;
        };

        let next_rel = rel_prefix.map(|prefix| normalize_path(&format!("{prefix}/{entry_name}")));

        if metadata.is_dir() {
            let Ok(child_canonical) = fs::canonicalize(&entry_path) else {
                result.skipped_count += 1;
                continue;
            };
            scan_dir(
                &entry_path,
                child_canonical,
                next_rel.as_deref(),
                visited_dirs,
                seen_paths,
                result,
            );
        } else if metadata.is_file() {
            record_file(&entry_path, &metadata, next_rel, seen_paths, result);
        }
    }
}

fn record_file(
    path: &Path,
    metadata: &fs::Metadata,
    relative_path: Option<String>,
    seen_paths: &mut HashSet<String>,
    result: &mut ScanResult,
) {
    if !is_supported_image_path(path) {
        return;
    }

    let raw_path = path.to_string_lossy();
    let norm_path = normalize_path(&raw_path);
    if !seen_paths.insert(dedup_key(&norm_path)) {
        return;
    }

    let name = extract_file_name(&norm_path);
    let norm_rel = relative_path.map(|rel| normalize_path(&rel));
    let size = metadata.len();
    let last_modified = modified_millis(metadata);
    let mime_type = mime_type_for_path(path).to_string();
    let group_name = extract_folder_label(Some(&norm_path), norm_rel.as_deref(), None);
    let id = compute_file_id(
        None,
        norm_rel.as_deref(),
        Some(&norm_path),
        &name,
        size,
        last_modified,
    );

    result.items.push(LibraryItem {
        name,
        path: Some(norm_path),
        relative_path: norm_rel,
        size,
        last_modified,
        mime_type,
        group_name,
        id,
        is_restored: false,
    });
}

fn dedup_key(norm_path: &str) -> String {
    if cfg!(windows) {
        norm_path.to_lowercase()
    } else {
        norm_path.to_string()
    }
}

fn root_dir_name(root: &Path) -> Option<String> {
    let name = root.file_name()?.to_string_lossy();
    let trimmed = name.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn modified_millis(metadata: &fs::Metadata) -> i64 {
    let Ok(modified) = metadata.modified() else {
        return 0;
    };
    match modified.duration_since(UNIX_EPOCH) {
        Ok(dur) => i64::try_from(dur.as_millis()).unwrap_or(0),
        Err(err) => {
            let neg = err.duration().as_millis();
            i64::try_from(neg).map_or(0, |ms| -ms)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::{
        SUPPORTED_EXTENSIONS, is_supported_image_path, merge_into_library, mime_type_for_path,
        scan_inputs,
    };
    use crate::id::normalize_path;
    use crate::model::{DEFAULT_MIME_TYPE, LibraryItem};

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(label: &str) -> Result<Self, Box<dyn Error>> {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "refflow-scanner-test-{label}-{}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&dir)?;
            Ok(Self(dir))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_file(path: &Path, bytes: &[u8]) -> Result<(), Box<dyn Error>> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, bytes)?;
        Ok(())
    }

    #[test]
    fn supported_extensions_case_insensitive_and_rejects_others() {
        assert_eq!(SUPPORTED_EXTENSIONS.len(), 10);
        for ext in SUPPORTED_EXTENSIONS {
            assert!(is_supported_image_path(Path::new(&format!("art.{ext}"))));
            let upper = ext.to_ascii_uppercase();
            assert!(is_supported_image_path(Path::new(&format!("art.{upper}"))));
            let mut chars = ext.chars();
            let mixed = chars.next().map_or_else(String::new, |first| {
                format!("{}{}", first.to_ascii_uppercase(), chars.as_str())
            });
            assert!(is_supported_image_path(Path::new(&format!("art.{mixed}"))));
        }

        for rejected in ["notes.txt", "painting.psd", "no_extension", ".hidden", "a."] {
            assert!(
                !is_supported_image_path(Path::new(rejected)),
                "expected {rejected} to be rejected"
            );
        }
    }

    #[test]
    fn mime_type_maps_all_supported_formats_and_falls_back() {
        let cases = [
            ("a.jpg", "image/jpeg"),
            ("a.JPEG", "image/jpeg"),
            ("a.Png", "image/png"),
            ("a.gif", "image/gif"),
            ("a.WEBP", "image/webp"),
            ("a.bmp", "image/bmp"),
            ("a.avif", "image/avif"),
            ("a.Svg", "image/svg+xml"),
            ("a.tif", "image/tiff"),
            ("a.TIFF", "image/tiff"),
            ("a.psd", DEFAULT_MIME_TYPE),
            ("noext", DEFAULT_MIME_TYPE),
        ];

        for (name, expected) in cases {
            assert_eq!(mime_type_for_path(Path::new(name)), expected, "for {name}");
        }
    }

    #[test]
    fn scans_recursive_directories_with_chinese_names_deterministically()
    -> Result<(), Box<dyn Error>> {
        let tmp = TempDirGuard::new("recursive")?;
        let root = tmp.path().join("人像参考");
        write_file(&root.join("Z_末图.PNG"), b"pngdata")?;
        write_file(&root.join("a_首图.jpg"), b"jpg")?;
        write_file(&root.join("说明.txt"), b"ignore me")?;
        write_file(&root.join("子目录/b_站姿.webp"), b"webpdata")?;
        write_file(&root.join("子目录/深层/c_动态.tif"), b"tiff")?;

        let result = scan_inputs(&[&root]);
        assert_eq!(result.skipped_count, 0);
        assert_eq!(result.items.len(), 4);

        let names: Vec<&str> = result.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["a_首图.jpg", "Z_末图.PNG", "b_站姿.webp", "c_动态.tif"]
        );

        let rels: Vec<Option<&str>> = result
            .items
            .iter()
            .map(|i| i.relative_path.as_deref())
            .collect();
        assert_eq!(
            rels,
            vec![
                Some("人像参考/a_首图.jpg"),
                Some("人像参考/Z_末图.PNG"),
                Some("人像参考/子目录/b_站姿.webp"),
                Some("人像参考/子目录/深层/c_动态.tif"),
            ]
        );

        for item in &result.items {
            assert_eq!(item.group_name, "人像参考");
            assert!(!item.is_restored);
            assert!(item.size > 0);
            assert!(item.id.starts_with("rel:人像参考/"));
        }

        assert_eq!(result.items[0].mime_type, "image/jpeg");
        assert_eq!(result.items[0].size, 3);
        assert_eq!(result.items[1].mime_type, "image/png");
        assert_eq!(result.items[2].mime_type, "image/webp");
        assert_eq!(result.items[3].mime_type, "image/tiff");

        Ok(())
    }

    #[test]
    fn mixed_files_and_folders_deduplicate_across_batch() -> Result<(), Box<dyn Error>> {
        let tmp = TempDirGuard::new("mixed")?;
        let folder = tmp.path().join("速写集");
        let in_folder = folder.join("pose.jpg");
        let standalone = tmp.path().join("单张文件夹").join("hero.png");
        write_file(&in_folder, b"12345")?;
        write_file(&standalone, b"6789")?;

        let inputs: Vec<PathBuf> = vec![
            folder.clone(),
            in_folder.clone(),
            standalone.clone(),
            standalone.clone(),
        ];
        let result = scan_inputs(&inputs);
        assert_eq!(result.skipped_count, 0);
        assert_eq!(result.items.len(), 2);

        let folder_item = &result.items[0];
        assert_eq!(folder_item.name, "pose.jpg");
        assert_eq!(
            folder_item.relative_path.as_deref(),
            Some("速写集/pose.jpg")
        );
        assert_eq!(folder_item.group_name, "速写集");
        assert_eq!(folder_item.id, "rel:速写集/pose.jpg");

        let standalone_item = &result.items[1];
        assert_eq!(standalone_item.name, "hero.png");
        assert_eq!(standalone_item.relative_path, None);
        assert_eq!(standalone_item.group_name, "单张文件夹");
        assert_eq!(
            standalone_item.id,
            format!("path:{}", normalize_path(&standalone.to_string_lossy()))
        );

        #[cfg(windows)]
        {
            let upper = PathBuf::from(in_folder.to_string_lossy().to_uppercase());
            let case_result = scan_inputs(&[in_folder, upper]);
            assert_eq!(case_result.items.len(), 1);
        }

        Ok(())
    }

    #[test]
    fn merge_into_library_skips_existing_paths_and_ids() -> Result<(), Box<dyn Error>> {
        let mut existing = vec![
            LibraryItem {
                name: "a.jpg".to_string(),
                path: Some("C:/Art/a.jpg".to_string()),
                relative_path: Some("Art/a.jpg".to_string()),
                size: 10,
                last_modified: 1,
                mime_type: "image/jpeg".to_string(),
                group_name: "Art".to_string(),
                id: "rel:Art/a.jpg".to_string(),
                is_restored: false,
            },
            LibraryItem {
                name: "pathless.png".to_string(),
                path: None,
                relative_path: None,
                size: 5,
                last_modified: 2,
                mime_type: "image/png".to_string(),
                group_name: "未分类".to_string(),
                id: "custom-id-1".to_string(),
                is_restored: false,
            },
        ];

        let dup_path = LibraryItem {
            name: "a.jpg".to_string(),
            path: Some(if cfg!(windows) {
                "c:\\art\\A.JPG".to_string()
            } else {
                "C:\\Art\\a.jpg".to_string()
            }),
            relative_path: None,
            size: 10,
            last_modified: 1,
            mime_type: "image/jpeg".to_string(),
            group_name: "Art".to_string(),
            id: "path:different-id".to_string(),
            is_restored: false,
        };
        let dup_id = LibraryItem {
            name: "copy.png".to_string(),
            path: Some("C:/Other/copy.png".to_string()),
            relative_path: Some("Art/a.jpg".to_string()),
            size: 10,
            last_modified: 1,
            mime_type: "image/png".to_string(),
            group_name: "Other".to_string(),
            id: "rel:Art/a.jpg".to_string(),
            is_restored: false,
        };
        let dup_pathless_id = LibraryItem {
            name: "pathless.png".to_string(),
            path: None,
            relative_path: None,
            size: 5,
            last_modified: 2,
            mime_type: "image/png".to_string(),
            group_name: "未分类".to_string(),
            id: "custom-id-1".to_string(),
            is_restored: false,
        };
        let fresh = LibraryItem {
            name: "b.webp".to_string(),
            path: Some("C:/Art/b.webp".to_string()),
            relative_path: None,
            size: 20,
            last_modified: 3,
            mime_type: "image/webp".to_string(),
            group_name: "Art".to_string(),
            id: "path:C:/Art/b.webp".to_string(),
            is_restored: false,
        };
        let fresh_dup_in_batch = fresh.clone();

        let added = merge_into_library(
            &mut existing,
            vec![
                dup_path,
                dup_id,
                dup_pathless_id,
                fresh.clone(),
                fresh_dup_in_batch,
            ],
        );

        assert_eq!(added, 1);
        assert_eq!(existing.len(), 3);
        assert_eq!(existing[2], fresh);
        Ok(())
    }

    #[test]
    fn missing_input_increments_skipped_count_without_panicking() -> Result<(), Box<dyn Error>> {
        let tmp = TempDirGuard::new("missing")?;
        let missing = tmp.path().join("does_not_exist.png");
        let existing_file = tmp.path().join("ok.jpg");
        write_file(&existing_file, b"ok")?;

        let result = scan_inputs(&[&missing, &existing_file]);
        assert_eq!(result.skipped_count, 1);
        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].name, "ok.jpg");
        Ok(())
    }

    #[test]
    fn directory_symlink_loop_terminates_gracefully() -> Result<(), Box<dyn Error>> {
        let tmp = TempDirGuard::new("symlink")?;
        let root = tmp.path().join("loop_root");
        let sub = root.join("sub");
        write_file(&sub.join("img.png"), b"png")?;
        let link = sub.join("back");

        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&root, &link).is_ok();
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_dir(&root, &link).is_ok();
        #[cfg(not(any(unix, windows)))]
        let linked = false;

        if !linked {
            return Ok(());
        }

        let result = scan_inputs(&[&root]);
        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].name, "img.png");
        Ok(())
    }
}
