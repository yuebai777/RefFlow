//! Unified path normalization, stable `FileId` derivation, thumbnail cache keys,
//! folder labeling, date-key validation, and legacy history ID migration.

use std::collections::{BTreeMap, BTreeSet};

/// Stable identifier for a reference image across sessions and stats records.
pub type FileId = String;

/// Minimal file metadata required to migrate legacy IDs to normalized `path:` IDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegacyFileRef<'a> {
    pub name: &'a str,
    pub path: &'a str,
    pub size: u64,
}

/// Normalizes path separators to `/` and collapses consecutive slashes.
///
/// Preserves letter case and Unicode characters to match Electron's
/// `String(p).replace(/\\/g, '/').replace(/\/+/g, '/')`.
#[must_use]
pub fn normalize_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut prev_slash = false;
    for ch in path.chars() {
        let ch = if ch == '\\' { '/' } else { ch };
        if ch == '/' {
            if !prev_slash {
                out.push('/');
                prev_slash = true;
            }
        } else {
            out.push(ch);
            prev_slash = false;
        }
    }
    out
}

/// Normalizes an optional path, returning `None` when absent or whitespace-only.
#[must_use]
pub fn normalize_path_opt(path: Option<&str>) -> Option<String> {
    let raw = path?;
    if raw.trim().is_empty() {
        return None;
    }
    Some(normalize_path(raw))
}

/// Extracts the last non-empty segment from a path split on `/` and `\`,
/// falling back to `"image"` when none exists.
#[must_use]
pub fn extract_file_name(path: &str) -> String {
    path.split(['/', '\\'])
        .rev()
        .find(|seg| !seg.is_empty())
        .unwrap_or("image")
        .to_string()
}

/// Derives a display folder label for an image with the following priority:
/// 1. Non-whitespace `group_name` (trimmed)
/// 2. First non-empty segment of normalized `relative_path` when it contains `/`
/// 3. Parent folder segment of normalized `path` when it has at least 2 non-empty segments
/// 4. `"未分类"`
#[must_use]
pub fn extract_folder_label(
    path: Option<&str>,
    relative_path: Option<&str>,
    group_name: Option<&str>,
) -> String {
    if let Some(group) = group_name {
        let trimmed = group.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }

    if let Some(rel) = normalize_path_opt(relative_path)
        && rel.contains('/')
        && let Some(first) = rel.split('/').find(|seg| !seg.is_empty())
    {
        return first.to_string();
    }

    if let Some(p) = normalize_path_opt(path)
        && let Some(parent) = p.split('/').filter(|seg| !seg.is_empty()).rev().nth(1)
    {
        return parent.to_string();
    }

    "未分类".to_string()
}

/// Computes the stable [`FileId`] matching Electron's `getFileId` / `fileIdentity` priority:
/// 1. Non-empty trimmed `explicit_id` (returned without altering existing prefixes)
/// 2. `rel:{normalized_relative_path}`
/// 3. `path:{normalized_path}`
/// 4. `{fallback_name}-{size}-{last_modified}` (where empty `name` becomes `"file"`)
#[must_use]
pub fn compute_file_id(
    explicit_id: Option<&str>,
    relative_path: Option<&str>,
    path: Option<&str>,
    name: &str,
    size: u64,
    last_modified: i64,
) -> FileId {
    if let Some(id) = explicit_id {
        let trimmed = id.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }

    if let Some(rel) = normalize_path_opt(relative_path) {
        return format!("rel:{rel}");
    }

    if let Some(p) = normalize_path_opt(path) {
        return format!("path:{p}");
    }

    let fallback_name = if name.is_empty() { "file" } else { name };
    format!("{fallback_name}-{size}-{last_modified}")
}

/// Computes the disk/memory thumbnail cache key for a file.
#[must_use]
pub fn compute_thumb_key(id: &str, path: Option<&str>, size: u64, last_modified: i64) -> String {
    if let Some(p) = normalize_path_opt(path) {
        format!("p:{p}|{size}|{last_modified}")
    } else {
        format!("id:{id}|{size}|{last_modified}")
    }
}

/// Returns the ordered legacy ID candidates for a file:
/// `["{name}-{size}", "{name}-0", "{name}"]`.
#[must_use]
pub fn legacy_id_candidates(name: &str, size: u64) -> [String; 3] {
    [
        format!("{name}-{size}"),
        format!("{name}-0"),
        name.to_string(),
    ]
}

/// Migrates legacy history IDs to normalized `path:` IDs using the supplied file list.
///
/// Empty strings from `raw` are dropped. For each file with a non-empty normalized path,
/// the first matching candidate from [`legacy_id_candidates`] is removed from the set,
/// replaced with `path:{normalized_path}`, and recorded in the returned remap table.
#[must_use]
pub fn migrate_legacy_history<'a>(
    raw: impl IntoIterator<Item = String>,
    files: impl IntoIterator<Item = LegacyFileRef<'a>>,
) -> (BTreeSet<FileId>, BTreeMap<FileId, FileId>) {
    let mut set: BTreeSet<FileId> = raw.into_iter().filter(|id| !id.is_empty()).collect();
    let mut remap: BTreeMap<FileId, FileId> = BTreeMap::new();

    for file in files {
        let Some(norm_path) = normalize_path_opt(Some(file.path)) else {
            continue;
        };
        let new_id = format!("path:{norm_path}");
        for legacy in legacy_id_candidates(file.name, file.size) {
            if set.remove(&legacy) {
                set.insert(new_id.clone());
                remap.insert(legacy, new_id);
                break;
            }
        }
    }

    (set, remap)
}

/// Validates a `YYYY-MM-DD` date key (ASCII digits, `-` separators, month `1..=12`, day `1..=31`).
#[must_use]
pub fn is_valid_date_key(s: &str) -> bool {
    let &[y0, y1, y2, y3, b'-', m0, m1, b'-', d0, d1] = s.as_bytes() else {
        return false;
    };
    if ![y0, y1, y2, y3, m0, m1, d0, d1]
        .iter()
        .all(u8::is_ascii_digit)
    {
        return false;
    }
    let month = (m0 - b'0') * 10 + (m1 - b'0');
    let day = (d0 - b'0') * 10 + (d1 - b'0');
    (1..=12).contains(&month) && (1..=31).contains(&day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_path_handles_slashes_unicode_and_empty() {
        assert_eq!(normalize_path(""), "");
        assert_eq!(
            normalize_path(r"C:\art\\poses///a.jpg"),
            "C:/art/poses/a.jpg"
        );
        assert_eq!(
            normalize_path(r"\\server\\share\img.png"),
            "/server/share/img.png"
        );
        assert_eq!(normalize_path("///a//b///"), "/a/b/");
        assert_eq!(normalize_path("/"), "/");
        assert_eq!(normalize_path(r"\\\"), "/");
        assert_eq!(
            normalize_path(r"C:\画集\速写\姿势 01.JPG"),
            "C:/画集/速写/姿势 01.JPG"
        );
    }

    #[test]
    fn normalize_path_opt_filters_none_and_whitespace() {
        assert_eq!(normalize_path_opt(None), None);
        assert_eq!(normalize_path_opt(Some("")), None);
        assert_eq!(normalize_path_opt(Some("   \t\n  ")), None);
        assert_eq!(
            normalize_path_opt(Some(r"D:\Refs\\a.png")),
            Some("D:/Refs/a.png".to_string())
        );
    }

    #[test]
    fn extract_file_name_splits_both_separators_and_falls_back() {
        assert_eq!(extract_file_name(r"C:\art\poses\figure.jpg"), "figure.jpg");
        assert_eq!(
            extract_file_name("C:/art/poses/人体速写.png"),
            "人体速写.png"
        );
        assert_eq!(extract_file_name("C:/art/poses/"), "poses");
        assert_eq!(extract_file_name("single.webp"), "single.webp");
        assert_eq!(extract_file_name(""), "image");
        assert_eq!(extract_file_name(r"///\\\"), "image");
    }

    #[test]
    fn extract_folder_label_follows_priority_and_fallbacks() {
        assert_eq!(
            extract_folder_label(
                Some("C:/art/poses/a.jpg"),
                Some("rel/a.jpg"),
                Some("  人体  ")
            ),
            "人体"
        );
        assert_eq!(
            extract_folder_label(
                Some("C:/art/poses/a.jpg"),
                Some(r"hands\sub\a.jpg"),
                Some("   ")
            ),
            "hands"
        );
        assert_eq!(
            extract_folder_label(Some("C:/art/poses/a.jpg"), Some("a.jpg"), None),
            "poses"
        );
        assert_eq!(
            extract_folder_label(Some(r"C:\画集\动态\a.jpg"), None, None),
            "动态"
        );
        assert_eq!(
            extract_folder_label(Some("a.jpg"), Some("a.jpg"), None),
            "未分类"
        );
        assert_eq!(extract_folder_label(Some("/a.jpg"), None, None), "未分类");
        assert_eq!(extract_folder_label(None, None, None), "未分类");
    }

    #[test]
    fn compute_file_id_covers_all_four_priority_tiers() {
        assert_eq!(
            compute_file_id(
                Some("  rel:custom/id.jpg  "),
                Some("poses/a.jpg"),
                Some("C:/art/a.jpg"),
                "a.jpg",
                123,
                456
            ),
            "rel:custom/id.jpg"
        );
        assert_eq!(
            compute_file_id(
                Some("path:C:/keep/as-is.jpg"),
                Some("poses/a.jpg"),
                Some("C:/art/a.jpg"),
                "a.jpg",
                123,
                456
            ),
            "path:C:/keep/as-is.jpg"
        );
        assert_eq!(
            compute_file_id(
                Some("   "),
                Some(r"poses\\a.jpg"),
                Some("C:/art/a.jpg"),
                "a.jpg",
                123,
                456
            ),
            "rel:poses/a.jpg"
        );
        assert_eq!(
            compute_file_id(
                None,
                Some("   "),
                Some(r"C:\art\\速写\a.jpg"),
                "a.jpg",
                123,
                456
            ),
            "path:C:/art/速写/a.jpg"
        );
        assert_eq!(
            compute_file_id(None, None, Some(""), "pose.png", 2048, 1_700_000_000),
            "pose.png-2048-1700000000"
        );
        assert_eq!(compute_file_id(None, None, None, "", 0, -1), "file-0--1");
    }

    #[test]
    fn compute_thumb_key_handles_path_and_id_branches() {
        assert_eq!(
            compute_thumb_key("rel:p/a.jpg", Some(r"C:\art\\a.jpg"), 512, 999),
            "p:C:/art/a.jpg|512|999"
        );
        assert_eq!(
            compute_thumb_key("rel:p/a.jpg", Some("   "), 512, 999),
            "id:rel:p/a.jpg|512|999"
        );
        assert_eq!(compute_thumb_key("file-0-1", None, 0, 1), "id:file-0-1|0|1");
    }

    #[test]
    fn legacy_id_candidates_orders_exact_zero_then_name() {
        assert_eq!(
            legacy_id_candidates("pose.jpg", 4096),
            [
                "pose.jpg-4096".to_string(),
                "pose.jpg-0".to_string(),
                "pose.jpg".to_string(),
            ]
        );
    }

    #[test]
    fn migrate_legacy_history_remaps_all_candidate_forms_and_keeps_others() {
        let raw = vec![
            "".to_string(),
            "a.jpg-100".to_string(),
            "a.jpg".to_string(),
            "b.png-0".to_string(),
            "速写.webp".to_string(),
            "unknown-999".to_string(),
            "path:C:/already/migrated.jpg".to_string(),
            "rel:folder/kept.jpg".to_string(),
        ];
        let files = [
            LegacyFileRef {
                name: "a.jpg",
                path: r"C:\art\\a.jpg",
                size: 100,
            },
            LegacyFileRef {
                name: "b.png",
                path: r"C:\art\b.png",
                size: 200,
            },
            LegacyFileRef {
                name: "速写.webp",
                path: r"D:\画集\速写.webp",
                size: 300,
            },
            LegacyFileRef {
                name: "no_path.jpg",
                path: "   ",
                size: 400,
            },
        ];

        let (set, remap) = migrate_legacy_history(raw, files);

        // First matching candidate (`a.jpg-100`) is removed and remapped; secondary `a.jpg` stays.
        let expected_set: BTreeSet<FileId> = [
            "path:C:/art/a.jpg",
            "a.jpg",
            "path:C:/art/b.png",
            "path:D:/画集/速写.webp",
            "unknown-999",
            "path:C:/already/migrated.jpg",
            "rel:folder/kept.jpg",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();

        let expected_remap: BTreeMap<FileId, FileId> = [
            ("a.jpg-100", "path:C:/art/a.jpg"),
            ("b.png-0", "path:C:/art/b.png"),
            ("速写.webp", "path:D:/画集/速写.webp"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();

        assert_eq!(set, expected_set);
        assert_eq!(remap, expected_remap);
    }

    #[test]
    fn is_valid_date_key_validates_strictly() {
        assert!(is_valid_date_key("2026-01-01"));
        assert!(is_valid_date_key("2026-12-31"));
        assert!(is_valid_date_key("0000-06-15"));

        assert!(!is_valid_date_key(""));
        assert!(!is_valid_date_key("2026-1-1"));
        assert!(!is_valid_date_key("2026-01-01 "));
        assert!(!is_valid_date_key("2026/01/01"));
        assert!(!is_valid_date_key("2026-00-10"));
        assert!(!is_valid_date_key("2026-13-10"));
        assert!(!is_valid_date_key("2026-01-00"));
        assert!(!is_valid_date_key("2026-01-32"));
        assert!(!is_valid_date_key("202a-01-01"));
        assert!(!is_valid_date_key("2026-０1-01"));
    }
}
