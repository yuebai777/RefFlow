use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use directories::BaseDirs;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const DEFAULT_WINDOW_WIDTH: f32 = 880.0;
pub const DEFAULT_WINDOW_HEIGHT: f32 = 600.0;
pub const MIN_WINDOW_WIDTH: f32 = 380.0;
pub const MIN_WINDOW_HEIGHT: f32 = 260.0;

const MIN_MAIN_RECT_WIDTH: i32 = 380;
const MIN_MAIN_RECT_HEIGHT: i32 = 260;
const MIN_MINI_RECT_WIDTH: i32 = 260;
const MIN_MINI_RECT_HEIGHT: i32 = 200;
const MAX_RECT_DIMENSION: i32 = 16_000;
const MAX_RECT_COORD: i32 = 32_000;

#[derive(Debug, Error)]
pub enum WindowStateError {
    #[error("failed to create state directory {path}: {source}")]
    CreateDir {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to serialize window state: {0}")]
    Serialize(#[from] serde_json::Error),
    #[error("failed to write window state atomically to {path}: {source}")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// Outer window rectangle in physical screen pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicalRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl PhysicalRect {
    #[must_use]
    pub fn from_tuple((x, y, width, height): (i32, i32, i32, i32)) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[must_use]
    pub fn to_tuple(self) -> (i32, i32, i32, i32) {
        (self.x, self.y, self.width, self.height)
    }

    #[must_use]
    pub fn sanitized(mut self, min_w: i32, min_h: i32) -> Self {
        let min_w = min_w.clamp(1, MAX_RECT_DIMENSION);
        let min_h = min_h.clamp(1, MAX_RECT_DIMENSION);
        self.width = self.width.clamp(min_w, MAX_RECT_DIMENSION);
        self.height = self.height.clamp(min_h, MAX_RECT_DIMENSION);
        self.x = self.x.clamp(-MAX_RECT_COORD, MAX_RECT_COORD);
        self.y = self.y.clamp(-MAX_RECT_COORD, MAX_RECT_COORD);
        self
    }
}

/// Persisted main window geometry and flags.
///
/// Compatible with both snake_case and legacy Electron camelCase (`isMaximized`, `isAlwaysOnTop`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f32>,
    #[serde(default = "default_width")]
    pub width: f32,
    #[serde(default = "default_height")]
    pub height: f32,
    #[serde(default, alias = "isMaximized")]
    pub is_maximized: bool,
    #[serde(default, alias = "isAlwaysOnTop")]
    pub is_always_on_top: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup_rect: Option<PhysicalRect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player_rect: Option<PhysicalRect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mini_rect: Option<PhysicalRect>,
}

fn default_width() -> f32 {
    DEFAULT_WINDOW_WIDTH
}

fn default_height() -> f32 {
    DEFAULT_WINDOW_HEIGHT
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            width: DEFAULT_WINDOW_WIDTH,
            height: DEFAULT_WINDOW_HEIGHT,
            is_maximized: false,
            is_always_on_top: false,
            setup_rect: None,
            player_rect: None,
            mini_rect: None,
        }
    }
}

impl WindowState {
    /// Clamps dimensions and strips non-finite coordinates so the window can never open off-screen or zero-sized.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        if !self.width.is_finite() || self.width < MIN_WINDOW_WIDTH {
            self.width = if self.width.is_finite() && self.width > 0.0 {
                MIN_WINDOW_WIDTH
            } else {
                DEFAULT_WINDOW_WIDTH
            };
        }
        if !self.height.is_finite() || self.height < MIN_WINDOW_HEIGHT {
            self.height = if self.height.is_finite() && self.height > 0.0 {
                MIN_WINDOW_HEIGHT
            } else {
                DEFAULT_WINDOW_HEIGHT
            };
        }

        let valid_xy = matches!(
            (self.x, self.y),
            (Some(x), Some(y))
                if x.is_finite()
                    && y.is_finite()
                    && (-10_000.0..=10_000.0).contains(&x)
                    && (-10_000.0..=10_000.0).contains(&y)
        );
        if !valid_xy {
            self.x = None;
            self.y = None;
        }
        self.setup_rect = self
            .setup_rect
            .map(|rect| rect.sanitized(MIN_MAIN_RECT_WIDTH, MIN_MAIN_RECT_HEIGHT));
        self.player_rect = self
            .player_rect
            .map(|rect| rect.sanitized(MIN_MAIN_RECT_WIDTH, MIN_MAIN_RECT_HEIGHT));
        self.mini_rect = self
            .mini_rect
            .map(|rect| rect.sanitized(MIN_MINI_RECT_WIDTH, MIN_MINI_RECT_HEIGHT));
        self
    }
}

/// Returns `%APPDATA%\RefFlow` on Windows (or platform config dir fallback).
pub fn app_data_dir() -> PathBuf {
    if let Some(base) = BaseDirs::new() {
        return base.config_dir().join("RefFlow");
    }
    PathBuf::from(".").join("RefFlowData")
}

/// Default location for `window-state.json`.
pub fn default_window_state_path() -> PathBuf {
    app_data_dir().join("window-state.json")
}

/// Loads `WindowState` from disk, falling back cleanly to `WindowState::default()` on missing or corrupt files.
pub fn load_window_state(path: &Path) -> WindowState {
    let Ok(raw) = fs::read_to_string(path) else {
        return WindowState::default();
    };
    serde_json::from_str::<WindowState>(&raw)
        .map(WindowState::sanitized)
        .unwrap_or_default()
}

/// Persists `WindowState` atomically via temp file + `fs::rename`.
pub fn save_window_state(path: &Path, state: &WindowState) -> Result<(), WindowStateError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| WindowStateError::CreateDir {
            path: parent.to_path_buf(),
            source,
        })?;
    }

    let sanitized = state.clone().sanitized();
    let payload = serde_json::to_string_pretty(&sanitized)?;

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("window-state.json");
    let tmp_path = path.with_file_name(format!("{file_name}.tmp.{}", std::process::id()));

    {
        let mut file = fs::File::create(&tmp_path).map_err(|source| WindowStateError::Write {
            path: tmp_path.clone(),
            source,
        })?;
        file.write_all(payload.as_bytes())
            .map_err(|source| WindowStateError::Write {
                path: tmp_path.clone(),
                source,
            })?;
        file.sync_all().map_err(|source| WindowStateError::Write {
            path: tmp_path.clone(),
            source,
        })?;
    }

    fs::rename(&tmp_path, path).map_err(|source| {
        let _ = fs::remove_file(&tmp_path);
        WindowStateError::Write {
            path: path.to_path_buf(),
            source,
        }
    })?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_path(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir()
            .join(format!("refflow_test_{}_{}", std::process::id(), nanos))
            .join(name)
    }

    #[test]
    fn roundtrip_atomic_save_and_load() {
        let path = unique_temp_path("window-state.json");
        let state = WindowState {
            x: Some(120.0),
            y: Some(80.0),
            width: 1280.0,
            height: 760.0,
            is_maximized: false,
            is_always_on_top: true,
            setup_rect: Some(PhysicalRect::from_tuple((-1910, 40, 920, 660))),
            player_rect: Some(PhysicalRect::from_tuple((120, 80, 1280, 820))),
            mini_rect: Some(PhysicalRect::from_tuple((-420, 640, 320, 260))),
        };

        save_window_state(&path, &state).expect("save should succeed");
        let loaded = load_window_state(&path);
        assert_eq!(loaded, state);

        // Overwrite atomically
        let updated = WindowState {
            is_maximized: true,
            is_always_on_top: false,
            ..state
        };
        save_window_state(&path, &updated).expect("overwrite should succeed");
        assert_eq!(load_window_state(&path), updated);

        if let Some(dir) = path.parent() {
            let _ = fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn parses_legacy_electron_camel_case_json() {
        let json = r#"{
            "x": 200,
            "y": 150,
            "width": 1100,
            "height": 850,
            "isMaximized": true,
            "isAlwaysOnTop": true
        }"#;
        let parsed: WindowState = serde_json::from_str(json).expect("should parse");
        assert_eq!(parsed.x, Some(200.0));
        assert_eq!(parsed.y, Some(150.0));
        assert!(parsed.is_maximized);
        assert!(parsed.is_always_on_top);
        assert_eq!(parsed.setup_rect, None);
        assert_eq!(parsed.player_rect, None);
        assert_eq!(parsed.mini_rect, None);
    }

    #[test]
    fn parses_legacy_snake_case_json_without_mode_rects() {
        let json = r#"{
            "width": 880,
            "height": 600,
            "is_maximized": false,
            "is_always_on_top": false
        }"#;
        let parsed: WindowState = serde_json::from_str(json).expect("should parse");
        assert_eq!(parsed, WindowState::default());
    }

    #[test]
    fn physical_rect_tuple_and_sanitization() {
        let tuple = (-1910, 120, 920, 660);
        let rect = PhysicalRect::from_tuple(tuple);
        assert_eq!(rect.to_tuple(), tuple);
        assert_eq!(rect.sanitized(380, 260), rect);

        let bad = WindowState {
            setup_rect: Some(PhysicalRect::from_tuple((-40_000, 40_000, 100, 50))),
            player_rect: Some(PhysicalRect::from_tuple((0, 0, 20_000, 19_000))),
            mini_rect: Some(PhysicalRect::from_tuple((-1910, 300, 120, 90))),
            ..WindowState::default()
        }
        .sanitized();

        assert_eq!(
            bad.setup_rect,
            Some(PhysicalRect::from_tuple((-32_000, 32_000, 380, 260)))
        );
        assert_eq!(
            bad.player_rect,
            Some(PhysicalRect::from_tuple((0, 0, 16_000, 16_000)))
        );
        assert_eq!(
            bad.mini_rect,
            Some(PhysicalRect::from_tuple((-1910, 300, 260, 200)))
        );
    }

    #[test]
    fn sanitizes_invalid_dimensions_and_coordinates() {
        let bad = WindowState {
            x: Some(f32::NAN),
            y: Some(50.0),
            width: 100.0,
            height: -50.0,
            is_maximized: false,
            is_always_on_top: false,
            setup_rect: None,
            player_rect: None,
            mini_rect: None,
        }
        .sanitized();

        assert_eq!(bad.x, None);
        assert_eq!(bad.y, None);
        assert_eq!(bad.width, MIN_WINDOW_WIDTH);
        assert_eq!(bad.height, DEFAULT_WINDOW_HEIGHT);
    }

    #[test]
    fn missing_or_corrupt_file_returns_default() {
        let path = unique_temp_path("corrupt.json");
        assert_eq!(load_window_state(&path), WindowState::default());

        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).expect("create temp dir");
        }
        fs::write(&path, "{not-valid-json").expect("write corrupt");
        assert_eq!(load_window_state(&path), WindowState::default());

        if let Some(dir) = path.parent() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}
