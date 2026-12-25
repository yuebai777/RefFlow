use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use directories::BaseDirs;
use serde::Serialize;
use serde::de::DeserializeOwned;
use thiserror::Error;

/// Default sliding debounce delay before flushing dirty state to disk.
pub const DEFAULT_DEBOUNCE_DURATION: Duration = Duration::from_millis(300);

static TEMP_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("failed to create directory {path}: {source}")]
    CreateDir {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to read file {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to serialize JSON: {0}")]
    Serialize(#[from] serde_json::Error),
    #[error("failed to deserialize JSON from {path}: {source}")]
    Deserialize {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("failed to write file {path}: {source}")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to rename {from} to {to}: {source}")]
    Rename {
        from: PathBuf,
        to: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to remove file {path}: {source}")]
    Remove {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// Returns `%APPDATA%\RefFlow` on Windows (or platform config dir fallback).
#[must_use]
pub fn app_data_dir() -> PathBuf {
    if let Some(base) = BaseDirs::new() {
        return base.config_dir().join("RefFlow");
    }
    PathBuf::from(".").join("RefFlowData")
}

/// Returns `%LOCALAPPDATA%\RefFlow` on Windows (or platform cache dir fallback).
#[must_use]
pub fn local_cache_dir() -> PathBuf {
    if let Some(base) = BaseDirs::new() {
        return base.cache_dir().join("RefFlow");
    }
    PathBuf::from(".").join("RefFlowCache")
}

/// Returns `%LOCALAPPDATA%\RefFlow\thumbs` for cached disk thumbnails.
#[must_use]
pub fn thumbs_cache_dir() -> PathBuf {
    local_cache_dir().join("thumbs")
}

/// Returns the default path for the main application state file (`data.json`).
#[must_use]
pub fn default_data_path() -> PathBuf {
    app_data_dir().join("data.json")
}

fn temp_path_for(path: &Path) -> PathBuf {
    let seq = TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let mut tmp_name = path
        .file_name()
        .map(OsStr::to_os_string)
        .unwrap_or_else(|| OsString::from("refflow"));
    tmp_name.push(format!(".tmp.{pid}.{seq}"));
    path.with_file_name(tmp_name)
}

/// Atomically writes bytes to `path` via a same-directory temp file, `sync_all`, and `fs::rename`.
pub fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| StorageError::CreateDir {
            path: parent.to_path_buf(),
            source,
        })?;
    }

    let tmp_path = temp_path_for(path);

    let write_result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(source) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(StorageError::Write {
            path: tmp_path,
            source,
        });
    }

    fs::rename(&tmp_path, path).map_err(|source| {
        let _ = fs::remove_file(&tmp_path);
        StorageError::Rename {
            from: tmp_path,
            to: path.to_path_buf(),
            source,
        }
    })
}

/// Serializes `value` as pretty JSON and writes it atomically to `path`.
pub fn write_json_atomic<T: Serialize + ?Sized>(
    path: &Path,
    value: &T,
) -> Result<(), StorageError> {
    let bytes = serde_json::to_vec_pretty(value)?;
    write_bytes_atomic(path, &bytes)
}

/// Reads and deserializes a JSON file from `path`.
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, StorageError> {
    let raw = fs::read_to_string(path).map_err(|source| StorageError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    serde_json::from_str(&raw).map_err(|source| StorageError::Deserialize {
        path: path.to_path_buf(),
        source,
    })
}

/// Reads and deserializes a JSON file from `path`, returning `T::default()` on any error.
pub fn read_json_or_default<T: DeserializeOwned + Default>(path: &Path) -> T {
    read_json(path).unwrap_or_default()
}

/// Removes `path` if it exists, ignoring `ErrorKind::NotFound`.
pub fn remove_file_if_exists(path: &Path) -> Result<(), StorageError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(source) => Err(StorageError::Remove {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Pure sliding-window debounce scheduler for coalescing frequent state writes.
#[derive(Debug, Clone)]
pub struct DebouncedSaver {
    delay: Duration,
    deadline: Option<Instant>,
}

impl Default for DebouncedSaver {
    fn default() -> Self {
        Self::new(DEFAULT_DEBOUNCE_DURATION)
    }
}

impl DebouncedSaver {
    /// Creates a new clean scheduler with the given debounce `delay`.
    #[must_use]
    pub fn new(delay: Duration) -> Self {
        Self {
            delay,
            deadline: None,
        }
    }

    /// Marks state as dirty and resets the flush deadline to `now + delay`.
    pub fn mark_dirty(&mut self, now: Instant) {
        self.deadline = Some(now + self.delay);
    }

    /// Returns the configured debounce delay.
    #[must_use]
    pub fn delay(&self) -> Duration {
        self.delay
    }

    /// Returns `true` if there is a pending dirty write scheduled.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.deadline.is_some()
    }

    /// Returns the time left until the pending write becomes due, or `None` if clean.
    #[must_use]
    pub fn remaining(&self, now: Instant) -> Option<Duration> {
        self.deadline
            .map(|deadline| deadline.saturating_duration_since(now))
    }

    /// Returns `true` if dirty and `now` has reached or passed the deadline.
    #[must_use]
    pub fn is_due(&self, now: Instant) -> bool {
        self.deadline.is_some_and(|deadline| now >= deadline)
    }

    /// Clears the pending deadline and returns `true` if a write was due at `now`.
    pub fn take_due(&mut self, now: Instant) -> bool {
        if self.is_due(now) {
            self.deadline = None;
            true
        } else {
            false
        }
    }

    /// Immediately clears any pending deadline and returns `true` if state was dirty.
    pub fn flush(&mut self) -> bool {
        self.deadline.take().is_some()
    }

    /// Clears any pending deadline without flushing.
    pub fn cancel(&mut self) {
        self.deadline = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "refflow-storage-test-{}-{}-{seq}-{label}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos())
            ));
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
    struct SampleData {
        count: u32,
        name: String,
    }

    fn assert_no_leftover_temp_files(dir: &Path) -> Result<(), std::io::Error> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let lossy = name.to_string_lossy();
            assert!(
                !lossy.contains(".tmp."),
                "unexpected leftover temp file: {lossy}"
            );
        }
        Ok(())
    }

    #[test]
    fn directory_helpers_are_consistent() {
        assert!(default_data_path().ends_with("data.json"));
        assert_eq!(default_data_path(), app_data_dir().join("data.json"));
        assert!(thumbs_cache_dir().ends_with("thumbs"));
        assert_eq!(thumbs_cache_dir(), local_cache_dir().join("thumbs"));
    }

    #[test]
    fn atomic_json_create_and_overwrite_leaves_no_temp_files()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = TempDir::new("json-overwrite");
        let path = temp.path.join("state.json");

        let first = SampleData {
            count: 42,
            name: "a much longer initial payload to verify full replacement".to_string(),
        };
        write_json_atomic(&path, &first)?;
        assert_eq!(read_json::<SampleData>(&path)?, first);
        assert_no_leftover_temp_files(&temp.path)?;

        let second = SampleData {
            count: 1,
            name: "short".to_string(),
        };
        write_json_atomic(&path, &second)?;
        assert_eq!(read_json::<SampleData>(&path)?, second);
        assert_no_leftover_temp_files(&temp.path)?;

        Ok(())
    }

    #[test]
    fn atomic_json_creates_nested_chinese_dirs_and_filenames()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = TempDir::new("chinese-path");
        let nested_dir = temp.path.join("参考图库").join("每日速写");
        let path = nested_dir.join("练习记录.json");

        let data = SampleData {
            count: 7,
            name: "人体动态速写".to_string(),
        };
        write_json_atomic(&path, &data)?;
        assert_eq!(read_json::<SampleData>(&path)?, data);
        assert_no_leftover_temp_files(&nested_dir)?;

        let slice_path = nested_dir.join("标签列表.json");
        let tags: &[&str] = &["手部", "全身"];
        write_json_atomic(&slice_path, tags)?;
        assert_eq!(
            read_json::<Vec<String>>(&slice_path)?,
            vec!["手部".to_string(), "全身".to_string()]
        );
        assert_no_leftover_temp_files(&nested_dir)?;

        Ok(())
    }

    #[test]
    fn atomic_bytes_write_create_and_overwrite() -> Result<(), Box<dyn std::error::Error>> {
        let temp = TempDir::new("bytes");
        let path = temp.path.join("nested").join("thumb.bin");

        let initial: &[u8] = &[0x89, b'P', b'N', b'G', 0x00, 0xFF, 0xFE, 0x01];
        write_bytes_atomic(&path, initial)?;
        assert_eq!(fs::read(&path)?, initial);

        let updated: &[u8] = &[0xDE, 0xAD, 0xBE, 0xEF];
        write_bytes_atomic(&path, updated)?;
        assert_eq!(fs::read(&path)?, updated);

        if let Some(parent) = path.parent() {
            assert_no_leftover_temp_files(parent)?;
        }

        Ok(())
    }

    #[test]
    fn read_json_errors_and_or_default_fallback() -> Result<(), Box<dyn std::error::Error>> {
        let temp = TempDir::new("read-errors");
        let missing = temp.path.join("missing.json");

        assert!(matches!(
            read_json::<SampleData>(&missing),
            Err(StorageError::Read { path, .. }) if path == missing
        ));
        assert_eq!(
            read_json_or_default::<SampleData>(&missing),
            SampleData::default()
        );

        let corrupt = temp.path.join("corrupt.json");
        write_bytes_atomic(&corrupt, b"{ not valid json")?;
        assert!(matches!(
            read_json::<SampleData>(&corrupt),
            Err(StorageError::Deserialize { path, .. }) if path == corrupt
        ));
        assert_eq!(
            read_json_or_default::<SampleData>(&corrupt),
            SampleData::default()
        );

        let valid = temp.path.join("valid.json");
        let expected = SampleData {
            count: 9,
            name: "ok".to_string(),
        };
        write_json_atomic(&valid, &expected)?;
        assert_eq!(read_json_or_default::<SampleData>(&valid), expected);

        Ok(())
    }

    #[test]
    fn remove_file_if_exists_handles_existing_and_missing() -> Result<(), Box<dyn std::error::Error>>
    {
        let temp = TempDir::new("remove");
        let path = temp.path.join("target.json");

        remove_file_if_exists(&path)?;
        write_bytes_atomic(&path, b"{}")?;
        assert!(path.exists());

        remove_file_if_exists(&path)?;
        assert!(!path.exists());
        remove_file_if_exists(&path)?;

        Ok(())
    }

    #[test]
    fn debounced_saver_sliding_window_and_controls() {
        let t0 = Instant::now();
        let mut saver = DebouncedSaver::default();

        assert_eq!(saver.delay(), DEFAULT_DEBOUNCE_DURATION);
        assert_eq!(saver.delay(), Duration::from_millis(300));
        assert!(!saver.is_dirty());
        assert_eq!(saver.remaining(t0), None);
        assert!(!saver.is_due(t0));
        assert!(!saver.take_due(t0));
        assert!(!saver.flush());

        saver.mark_dirty(t0);
        assert!(saver.is_dirty());
        assert_eq!(saver.remaining(t0), Some(Duration::from_millis(300)));
        assert_eq!(
            saver.remaining(t0 + Duration::from_millis(100)),
            Some(Duration::from_millis(200))
        );
        assert!(!saver.is_due(t0 + Duration::from_millis(299)));
        assert!(!saver.take_due(t0 + Duration::from_millis(299)));
        assert!(saver.is_dirty());

        // Repeated dirty mark resets the deadline to now + delay.
        let t1 = t0 + Duration::from_millis(200);
        saver.mark_dirty(t1);
        assert!(!saver.is_due(t0 + Duration::from_millis(300)));
        assert!(!saver.is_due(t0 + Duration::from_millis(499)));
        assert_eq!(
            saver.remaining(t0 + Duration::from_millis(350)),
            Some(Duration::from_millis(150))
        );

        let due = t0 + Duration::from_millis(500);
        assert!(saver.is_due(due));
        assert!(saver.is_due(due + Duration::from_millis(50)));
        assert_eq!(saver.remaining(due), Some(Duration::ZERO));
        assert_eq!(
            saver.remaining(due + Duration::from_millis(50)),
            Some(Duration::ZERO)
        );
        assert!(saver.take_due(due));
        assert!(!saver.is_dirty());
        assert_eq!(saver.remaining(due), None);
        assert!(!saver.take_due(due + Duration::from_millis(100)));

        // Flush forces immediate dirty clear.
        saver.mark_dirty(due);
        assert!(saver.flush());
        assert!(!saver.is_dirty());
        assert!(!saver.flush());

        // Cancel clears without flushing.
        saver.mark_dirty(due);
        saver.cancel();
        assert!(!saver.is_dirty());
        assert_eq!(saver.remaining(due + Duration::from_secs(1)), None);
        assert!(!saver.take_due(due + Duration::from_secs(1)));
        assert!(!saver.flush());

        // Zero-delay scheduler is immediately due.
        let mut immediate = DebouncedSaver::new(Duration::ZERO);
        immediate.mark_dirty(t0);
        assert!(immediate.is_due(t0));
        assert!(immediate.take_due(t0));
        assert!(!immediate.is_dirty());
    }
}
