use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::id::{
    FileId, compute_file_id, extract_file_name, extract_folder_label, normalize_path_opt,
};

/// Duration value sentinel representing an infinite per-image timer (`∞`).
pub const INFINITE_DURATION_SECS: u32 = 999_999;
/// Default fixed-mode duration in seconds.
pub const DEFAULT_DURATION_SECS: u32 = 60;
/// Default break duration between class stages in seconds.
pub const DEFAULT_BREAK_DURATION_SECS: u32 = 5;
/// Minimum allowed break duration between class stages in seconds.
pub const MIN_BREAK_DURATION_SECS: u32 = 1;
/// Maximum allowed break duration between class stages in seconds.
pub const MAX_BREAK_DURATION_SECS: u32 = 60;
/// Maximum allowed fixed count (0 means "all images in one round").
pub const MAX_FIXED_COUNT: u32 = 999;
/// Default MIME type fallback matching Electron's `cloneFileForState`.
pub const DEFAULT_MIME_TYPE: &str = "image/jpeg";
/// Default folder label matching Electron's `getFolderLabel`.
pub const DEFAULT_FOLDER_LABEL: &str = "未分类";

fn default_true() -> bool {
    true
}

fn default_duration() -> u32 {
    DEFAULT_DURATION_SECS
}

fn default_stage_count() -> u32 {
    5
}

fn default_break_duration() -> u32 {
    DEFAULT_BREAK_DURATION_SECS
}

fn default_mime_type() -> String {
    DEFAULT_MIME_TYPE.to_string()
}

fn default_folder_label() -> String {
    DEFAULT_FOLDER_LABEL.to_string()
}

#[derive(Deserialize)]
#[serde(untagged)]
enum LenientU64 {
    UInt(u64),
    Int(i64),
    Float(f64),
    Str(String),
    Null,
}

fn parse_lenient_u64(v: LenientU64, fallback: u64) -> u64 {
    match v {
        LenientU64::UInt(n) => n,
        LenientU64::Int(n) if n >= 0 => n.cast_unsigned(),
        LenientU64::Int(_) => fallback,
        LenientU64::Float(f) if f.is_finite() && f >= 0.0 => {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let n = f.round() as u64;
            n
        }
        LenientU64::Float(_) => fallback,
        LenientU64::Str(s) => {
            let trimmed = s.trim();
            if let Ok(n) = trimmed.parse::<u64>() {
                n
            } else if let Ok(f) = trimmed.parse::<f64>()
                && f.is_finite()
                && f >= 0.0
            {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let n = f.round() as u64;
                n
            } else {
                fallback
            }
        }
        LenientU64::Null => fallback,
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum LenientI64 {
    Int(i64),
    UInt(u64),
    Float(f64),
    Str(String),
    Null,
}

fn parse_lenient_i64(v: LenientI64, fallback: i64) -> i64 {
    match v {
        LenientI64::Int(n) => n,
        LenientI64::UInt(n) => i64::try_from(n).unwrap_or(i64::MAX),
        LenientI64::Float(f) if f.is_finite() => {
            #[allow(clippy::cast_possible_truncation)]
            let n = f.round() as i64;
            n
        }
        LenientI64::Float(_) => fallback,
        LenientI64::Str(s) => {
            let trimmed = s.trim();
            if let Ok(n) = trimmed.parse::<i64>() {
                n
            } else if let Ok(f) = trimmed.parse::<f64>()
                && f.is_finite()
            {
                #[allow(clippy::cast_possible_truncation)]
                let n = f.round() as i64;
                n
            } else {
                fallback
            }
        }
        LenientI64::Null => fallback,
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum LenientBool {
    Bool(bool),
    Int(i64),
    Str(String),
    Null,
}

fn parse_lenient_bool(v: LenientBool, fallback: bool) -> bool {
    match v {
        LenientBool::Bool(b) => b,
        LenientBool::Int(n) => n != 0,
        LenientBool::Str(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => true,
            "false" | "0" | "no" => false,
            _ => fallback,
        },
        LenientBool::Null => fallback,
    }
}

fn de_u32_with_default<'de, D>(deserializer: D, default: u32) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<LenientU64>::deserialize(deserializer)?;
    let val = raw.map_or(u64::from(default), |v| {
        parse_lenient_u64(v, u64::from(default))
    });
    Ok(u32::try_from(val).unwrap_or(u32::MAX))
}

fn de_u32_duration<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    de_u32_with_default(deserializer, DEFAULT_DURATION_SECS)
}

fn de_u32_zero<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    de_u32_with_default(deserializer, 0)
}

fn de_u32_stage_count<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    de_u32_with_default(deserializer, 5)
}

fn de_u32_break_duration<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    de_u32_with_default(deserializer, DEFAULT_BREAK_DURATION_SECS)
}

fn de_u64_zero<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<LenientU64>::deserialize(deserializer)?;
    Ok(raw.map_or(0, |v| parse_lenient_u64(v, 0)))
}

fn de_i64_zero<'de, D>(deserializer: D) -> Result<i64, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<LenientI64>::deserialize(deserializer)?;
    Ok(raw.map_or(0, |v| parse_lenient_i64(v, 0)))
}

fn de_u8_zero<'de, D>(deserializer: D) -> Result<u8, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<LenientU64>::deserialize(deserializer)?;
    let val = raw.map_or(0, |v| parse_lenient_u64(v, 0));
    Ok(u8::try_from(val).unwrap_or(u8::MAX))
}

fn de_bool_default_false<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<LenientBool>::deserialize(deserializer)?;
    Ok(raw.is_some_and(|v| parse_lenient_bool(v, false)))
}

fn de_bool_default_true<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<LenientBool>::deserialize(deserializer)?;
    Ok(raw.is_none_or(|v| parse_lenient_bool(v, true)))
}

fn de_string_default_empty<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_default())
}

fn de_string_mime<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let s = Option::<String>::deserialize(deserializer)?;
    Ok(s.filter(|v| !v.trim().is_empty())
        .unwrap_or_else(default_mime_type))
}

fn de_string_folder<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let s = Option::<String>::deserialize(deserializer)?;
    Ok(s.filter(|v| !v.trim().is_empty())
        .unwrap_or_else(default_folder_label))
}

fn de_fit_mode<'de, D>(deserializer: D) -> Result<FitMode, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    Ok(match raw.as_deref().map(str::trim) {
        Some(s) if s.eq_ignore_ascii_case("cover") => FitMode::Cover,
        _ => FitMode::Contain,
    })
}

fn de_playback_order<'de, D>(deserializer: D) -> Result<PlaybackOrder, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    Ok(match raw.as_deref().map(str::trim) {
        Some(s) if s.eq_ignore_ascii_case("ordered") => PlaybackOrder::Ordered,
        _ => PlaybackOrder::Random,
    })
}

fn de_theme_mode<'de, D>(deserializer: D) -> Result<ThemeMode, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<String>::deserialize(deserializer)?;
    Ok(match raw.as_deref().map(str::trim) {
        Some(s) if s.eq_ignore_ascii_case("light") => ThemeMode::Light,
        Some(s) if s.eq_ignore_ascii_case("system") => ThemeMode::System,
        _ => ThemeMode::Dark,
    })
}

fn de_history_set<'de, D>(deserializer: D) -> Result<BTreeSet<FileId>, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = Option::<Vec<String>>::deserialize(deserializer)?;
    Ok(raw
        .unwrap_or_default()
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect())
}

fn ser_history_set<S>(set: &BTreeSet<FileId>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    let items: Vec<&str> = set.iter().map(String::as_str).collect();
    items.serialize(serializer)
}

/// Image display fit mode inside the playback and mini-mode canvas.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FitMode {
    #[default]
    Contain,
    Cover,
}

impl FitMode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Contain => "contain",
            Self::Cover => "cover",
        }
    }
}

/// Queue ordering strategy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaybackOrder {
    #[default]
    Random,
    Ordered,
}

impl PlaybackOrder {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Random => "random",
            Self::Ordered => "ordered",
        }
    }
}

/// Application UI color theme preference.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}

impl ThemeMode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::System => "system",
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "夜间",
            Self::Light => "日间",
            Self::System => "跟随系统",
        }
    }

    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::System,
            Self::System => Self::Dark,
        }
    }
}

/// A reference image entry in the global library, a class stage, or a preset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItem {
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relative_path: Option<String>,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub last_modified: i64,
    #[serde(rename = "type", default = "default_mime_type")]
    pub mime_type: String,
    #[serde(default = "default_folder_label")]
    pub group_name: String,
    #[serde(default)]
    pub id: FileId,
    #[serde(default)]
    pub is_restored: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawLibraryItemObject {
    #[serde(default, deserialize_with = "de_string_default_empty")]
    name: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default, alias = "webkitRelativePath")]
    relative_path: Option<String>,
    #[serde(default, deserialize_with = "de_u64_zero")]
    size: u64,
    #[serde(default, deserialize_with = "de_i64_zero")]
    last_modified: i64,
    #[serde(
        rename = "type",
        default = "default_mime_type",
        deserialize_with = "de_string_mime"
    )]
    mime_type: String,
    #[serde(
        default = "default_folder_label",
        alias = "folder",
        deserialize_with = "de_string_folder"
    )]
    group_name: String,
    #[serde(default, deserialize_with = "de_string_default_empty")]
    id: String,
    #[serde(default, deserialize_with = "de_bool_default_false")]
    is_restored: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawLibraryEntry {
    Path(String),
    Object(RawLibraryItemObject),
}

impl<'de> Deserialize<'de> for LibraryItem {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        match RawLibraryEntry::deserialize(deserializer)? {
            RawLibraryEntry::Path(p) => Ok(Self::from_path(p)),
            RawLibraryEntry::Object(obj) => {
                let norm_path = normalize_path_opt(obj.path.as_deref());
                let norm_rel = normalize_path_opt(obj.relative_path.as_deref());
                let name = if !obj.name.trim().is_empty() {
                    obj.name
                } else if let Some(p) = norm_path.as_deref() {
                    extract_file_name(p)
                } else if let Some(r) = norm_rel.as_deref() {
                    extract_file_name(r)
                } else {
                    "image".to_string()
                };
                let explicit_group = (obj.group_name != DEFAULT_FOLDER_LABEL
                    && !obj.group_name.trim().is_empty())
                .then_some(obj.group_name.as_str());
                let group_name =
                    extract_folder_label(norm_path.as_deref(), norm_rel.as_deref(), explicit_group);
                let id = compute_file_id(
                    (!obj.id.trim().is_empty()).then_some(obj.id.as_str()),
                    norm_rel.as_deref(),
                    norm_path.as_deref(),
                    &name,
                    obj.size,
                    obj.last_modified,
                );
                Ok(Self {
                    name,
                    path: norm_path,
                    relative_path: norm_rel,
                    size: obj.size,
                    last_modified: obj.last_modified,
                    mime_type: obj.mime_type,
                    group_name,
                    id,
                    is_restored: obj.is_restored,
                })
            }
        }
    }
}

impl LibraryItem {
    /// Builds a restored `LibraryItem` from a local filesystem path.
    #[must_use]
    pub fn from_path(raw_path: impl AsRef<str>) -> Self {
        let norm_path = normalize_path_opt(Some(raw_path.as_ref()));
        let name = norm_path
            .as_deref()
            .map_or_else(|| "image".to_string(), extract_file_name);
        let group_name = extract_folder_label(norm_path.as_deref(), None, None);
        let id = compute_file_id(None, None, norm_path.as_deref(), &name, 0, 0);
        Self {
            name,
            path: norm_path,
            relative_path: None,
            size: 0,
            last_modified: 0,
            mime_type: default_mime_type(),
            group_name,
            id,
            is_restored: true,
        }
    }

    /// Ensures `path`, `relative_path`, `name`, `group_name`, and `id` are normalized consistently.
    #[must_use]
    pub fn normalized(mut self) -> Self {
        self.path = normalize_path_opt(self.path.as_deref());
        self.relative_path = normalize_path_opt(self.relative_path.as_deref());
        if self.name.trim().is_empty() {
            self.name = self
                .path
                .as_deref()
                .or(self.relative_path.as_deref())
                .map_or_else(|| "image".to_string(), extract_file_name);
        }
        let explicit_group = (self.group_name != DEFAULT_FOLDER_LABEL
            && !self.group_name.trim().is_empty())
        .then_some(self.group_name.as_str());
        self.group_name = extract_folder_label(
            self.path.as_deref(),
            self.relative_path.as_deref(),
            explicit_group,
        );
        self.id = compute_file_id(
            (!self.id.trim().is_empty()).then_some(self.id.as_str()),
            self.relative_path.as_deref(),
            self.path.as_deref(),
            &self.name,
            self.size,
            self.last_modified,
        );
        if self.mime_type.trim().is_empty() {
            self.mime_type = default_mime_type();
        }
        self
    }

    /// Returns a copy suitable for persisting as Electron-compatible metadata (only items with `path` should be stored).
    #[must_use]
    pub fn has_path(&self) -> bool {
        self.path.as_deref().is_some_and(|p| !p.trim().is_empty())
    }
}

/// User playback and display settings, compatible with Electron `refFlow_settings_v2`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default = "default_duration", deserialize_with = "de_u32_duration")]
    pub duration: u32,
    #[serde(default, deserialize_with = "de_bool_default_false")]
    pub is_class_mode: bool,
    #[serde(default, deserialize_with = "de_bool_default_false")]
    pub grayscale: bool,
    #[serde(default, deserialize_with = "de_bool_default_false")]
    pub flip_horizontal: bool,
    #[serde(default, deserialize_with = "de_bool_default_false")]
    pub random_flip: bool,
    #[serde(default, deserialize_with = "de_fit_mode")]
    pub fit_mode: FitMode,
    #[serde(default, deserialize_with = "de_u32_zero")]
    pub count: u32,
    #[serde(default = "default_true", deserialize_with = "de_bool_default_true")]
    pub enable_stage_alert: bool,
    #[serde(default = "default_true", deserialize_with = "de_bool_default_true")]
    pub auto_continue: bool,
    #[serde(
        default = "default_break_duration",
        deserialize_with = "de_u32_break_duration"
    )]
    pub break_duration: u32,
    #[serde(default, deserialize_with = "de_playback_order")]
    pub playback_order: PlaybackOrder,
    #[serde(default, deserialize_with = "de_bool_default_false")]
    pub prefer_undrawn: bool,
    #[serde(default = "default_true", deserialize_with = "de_bool_default_true")]
    pub sound_enabled: bool,
    #[serde(default, deserialize_with = "de_theme_mode")]
    pub theme_mode: ThemeMode,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            duration: DEFAULT_DURATION_SECS,
            is_class_mode: false,
            grayscale: false,
            flip_horizontal: false,
            random_flip: false,
            fit_mode: FitMode::Contain,
            count: 0,
            enable_stage_alert: true,
            auto_continue: true,
            break_duration: DEFAULT_BREAK_DURATION_SECS,
            playback_order: PlaybackOrder::Random,
            prefer_undrawn: false,
            sound_enabled: true,
            theme_mode: ThemeMode::Dark,
        }
    }
}

impl Settings {
    /// Returns whether the per-image timer is set to infinite mode (`∞`).
    #[must_use]
    pub fn is_infinite_duration(&self) -> bool {
        self.duration >= INFINITE_DURATION_SECS
    }

    /// Clamps numeric fields into valid domain bounds.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        if self.duration == 0 {
            self.duration = DEFAULT_DURATION_SECS;
        }
        self.count = self.count.min(MAX_FIXED_COUNT);
        self.break_duration = self
            .break_duration
            .clamp(MIN_BREAK_DURATION_SECS, MAX_BREAK_DURATION_SECS);
        self
    }
}

/// One stage inside a class-mode practice session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassStage {
    #[serde(default = "default_duration", deserialize_with = "de_u32_duration")]
    pub duration: u32,
    #[serde(
        default = "default_stage_count",
        deserialize_with = "de_u32_stage_count"
    )]
    pub count: u32,
    #[serde(default)]
    pub stage_files: Vec<LibraryItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_name: Option<String>,
}

impl Default for ClassStage {
    fn default() -> Self {
        Self {
            duration: DEFAULT_DURATION_SECS,
            count: 5,
            stage_files: Vec::new(),
            folder_name: None,
        }
    }
}

impl ClassStage {
    /// Ensures valid duration/count and normalizes stage file items.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        if self.duration == 0 {
            self.duration = DEFAULT_DURATION_SECS;
        }
        if self.count == 0 {
            self.count = 1;
        }
        self.stage_files = self
            .stage_files
            .into_iter()
            .map(LibraryItem::normalized)
            .filter(LibraryItem::has_path)
            .collect();
        self.folder_name = self.folder_name.filter(|s| !s.trim().is_empty());
        self
    }
}

/// Default 3-stage class schedule matching Electron v1.2.0 (`30s×5`, `60s×5`, `300s×2`).
#[must_use]
pub fn default_class_stages() -> Vec<ClassStage> {
    vec![
        ClassStage {
            duration: 30,
            count: 5,
            stage_files: Vec::new(),
            folder_name: None,
        },
        ClassStage {
            duration: 60,
            count: 5,
            stage_files: Vec::new(),
            folder_name: None,
        },
        ClassStage {
            duration: 300,
            count: 2,
            stage_files: Vec::new(),
            folder_name: None,
        },
    ]
}

/// Per-image practice statistics, keyed by `FileId`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PracticeStat {
    #[serde(default, deserialize_with = "de_u32_zero")]
    pub times: u32,
    #[serde(default, deserialize_with = "de_i64_zero")]
    pub last_drawn: i64,
    #[serde(default, deserialize_with = "de_u8_zero")]
    pub rating: u8,
    #[serde(default, deserialize_with = "de_string_default_empty")]
    pub note: String,
}

impl PracticeStat {
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.rating = self.rating.min(5);
        self
    }
}

/// Daily practice aggregate keyed by local `YYYY-MM-DD`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyLogEntry {
    #[serde(default, deserialize_with = "de_u32_zero")]
    pub count: u32,
    #[serde(default, deserialize_with = "de_u64_zero")]
    pub seconds: u64,
}

/// Saved workspace preset, compatible with Electron `refFlow_presets`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    #[serde(default, deserialize_with = "de_string_default_empty")]
    pub id: String,
    #[serde(default, deserialize_with = "de_string_default_empty")]
    pub name: String,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default = "default_class_stages")]
    pub class_stages: Vec<ClassStage>,
    #[serde(default = "default_true", deserialize_with = "de_bool_default_true")]
    pub use_global_history: bool,
    #[serde(
        default,
        deserialize_with = "de_history_set",
        serialize_with = "ser_history_set"
    )]
    pub local_history: BTreeSet<FileId>,
    #[serde(default)]
    pub saved_paths: Vec<LibraryItem>,
}

impl Preset {
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.settings = self.settings.sanitized();
        if self.class_stages.is_empty() {
            self.class_stages = default_class_stages();
        } else {
            self.class_stages = self
                .class_stages
                .into_iter()
                .map(ClassStage::sanitized)
                .collect();
        }
        self.saved_paths = self
            .saved_paths
            .into_iter()
            .map(LibraryItem::normalized)
            .filter(LibraryItem::has_path)
            .collect();
        self.local_history.retain(|id| !id.is_empty());
        self
    }
}

/// Mapping from `FileId` to last known local file path for previewing drawn history items removed from the library.
pub type HistoryPaths = BTreeMap<FileId, String>;

/// Complete persisted application state for RefFlow v2.0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppData {
    #[serde(default)]
    pub library: Vec<LibraryItem>,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default = "default_class_stages")]
    pub class_stages: Vec<ClassStage>,
    #[serde(
        default,
        deserialize_with = "de_history_set",
        serialize_with = "ser_history_set"
    )]
    pub drawn_history: BTreeSet<FileId>,
    #[serde(default)]
    pub history_paths: HistoryPaths,
    #[serde(default)]
    pub practice_stats: BTreeMap<FileId, PracticeStat>,
    #[serde(default)]
    pub daily_log: BTreeMap<String, DailyLogEntry>,
    #[serde(default)]
    pub presets: Vec<Preset>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_active_preset_id: Option<String>,
}

impl Default for AppData {
    fn default() -> Self {
        Self {
            library: Vec::new(),
            settings: Settings::default(),
            class_stages: default_class_stages(),
            drawn_history: BTreeSet::new(),
            history_paths: BTreeMap::new(),
            practice_stats: BTreeMap::new(),
            daily_log: BTreeMap::new(),
            presets: Vec::new(),
            last_active_preset_id: None,
        }
    }
}

impl AppData {
    /// Normalizes all nested fields, filters invalid empty-path entries, and ensures class stages are non-empty.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.library = self
            .library
            .into_iter()
            .map(LibraryItem::normalized)
            .filter(LibraryItem::has_path)
            .collect();
        self.settings = self.settings.sanitized();
        if self.class_stages.is_empty() {
            self.class_stages = default_class_stages();
        } else {
            self.class_stages = self
                .class_stages
                .into_iter()
                .map(ClassStage::sanitized)
                .collect();
        }
        self.drawn_history.retain(|id| !id.is_empty());
        self.history_paths = self
            .history_paths
            .into_iter()
            .filter_map(|(k, v)| {
                let norm = normalize_path_opt(Some(&v))?;
                (!k.is_empty()).then_some((k, norm))
            })
            .collect();
        self.practice_stats = self
            .practice_stats
            .into_iter()
            .filter(|(k, _)| !k.is_empty())
            .map(|(k, v)| (k, v.sanitized()))
            .collect();
        self.daily_log.retain(|k, _| !k.is_empty());
        self.presets = self.presets.into_iter().map(Preset::sanitized).collect();
        self.last_active_preset_id = self
            .last_active_preset_id
            .filter(|id| !id.trim().is_empty());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::{Settings, ThemeMode};

    #[test]
    fn theme_mode_helpers_and_cycle() {
        assert_eq!(ThemeMode::default(), ThemeMode::Dark);
        assert_eq!(ThemeMode::Dark.as_str(), "dark");
        assert_eq!(ThemeMode::Light.as_str(), "light");
        assert_eq!(ThemeMode::System.as_str(), "system");
        assert_eq!(ThemeMode::Dark.label(), "夜间");
        assert_eq!(ThemeMode::Light.label(), "日间");
        assert_eq!(ThemeMode::System.label(), "跟随系统");
        assert_eq!(ThemeMode::Dark.next(), ThemeMode::Light);
        assert_eq!(ThemeMode::Light.next(), ThemeMode::System);
        assert_eq!(ThemeMode::System.next(), ThemeMode::Dark);
    }

    #[test]
    fn settings_theme_mode_deserializes_leniently() {
        let parse = |json: &str| match serde_json::from_str::<Settings>(json) {
            Ok(s) => s.theme_mode,
            Err(err) => panic!("settings JSON should deserialize: {err}"),
        };

        assert_eq!(parse("{}"), ThemeMode::Dark);
        assert_eq!(parse(r#"{"themeMode": null}"#), ThemeMode::Dark);
        assert_eq!(parse(r#"{"themeMode": "LIGHT"}"#), ThemeMode::Light);
        assert_eq!(parse(r#"{"themeMode": " system "}"#), ThemeMode::System);
        assert_eq!(parse(r#"{"themeMode": "unknown"}"#), ThemeMode::Dark);
        assert_eq!(parse(r#"{"themeMode": "dark"}"#), ThemeMode::Dark);
    }
}
