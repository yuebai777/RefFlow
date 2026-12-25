#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui::{
    AnyWindowHandle, AppContext as _, Bounds, Context, FocusHandle, RenderImage, Subscription,
    Task, TitlebarOptions, Window, WindowAppearance, WindowBounds, WindowOptions, px, size,
};
use refflow_core::{
    AppData, ClassStage, DEFAULT_BFS_MAX_DEPTH, DEFAULT_BREAK_DURATION_SECS, DEFAULT_DURATION_SECS,
    DebouncedSaver, FileId, FitMode, INFINITE_DURATION_SECS, LibraryItem, Milestone, PlaybackOrder,
    Preset, PresetSnapshot, Rng, SessionItem, SessionPhase, SessionTimer, Settings, ThemeMode,
    build_sequence, check_files_exist, clear_all_practice_records, compute_thumb_key,
    default_class_stages, estimated_total_seconds, export_backup_file, generate_session_queue,
    has_drawn_conflict, has_unsaved_changes, import_backup_file, insert_queue_item,
    merge_into_library, move_queue_item_within_stage, record_daily_seconds, record_practice,
    relink_app_data, remove_drawn_from_queue, remove_queue_item, replace_with_random_other,
    scan_inputs, update_practice_note, update_practice_rating,
    window_state::{PhysicalRect, WindowState, save_window_state},
    write_json_atomic,
};
use refflow_core::{
    app_data_dir, default_data_path, default_electron_leveldb_dir, has_electron_leveldb,
    is_app_data_effectively_empty, migrate_from_electron_leveldb, read_json_or_default,
    thumbs_cache_dir,
};

use crate::audio;
use crate::media::image_loader::decode_for_display_opts;
use crate::media::lru::{
    BoundedLruCache, DEFAULT_THUMB_CACHE_MAX_BYTES, DEFAULT_THUMB_CACHE_MAX_ENTRIES, FrameSlotCache,
};
use crate::media::thumb_cache::{ThumbRequest, ThumbWorkerPool};
use crate::platform;
use crate::ui::theme;
use crate::ui::widgets::ToastKind;

/// Maximum number of cards rendered per page in the Library Manager modal.
pub const LIBRARY_PAGE_SIZE: usize = 60;
/// Mini floating window width in logical pixels.
pub const MINI_WINDOW_WIDTH: i32 = 440;
/// Mini floating window height in logical pixels.
pub const MINI_WINDOW_HEIGHT: i32 = 330;
/// Margin from screen work area edge when entering mini mode.
pub const MINI_WINDOW_MARGIN: i32 = 20;
/// Dedicated Practice Window title and sizing defaults.
pub const PLAYER_WINDOW_TITLE: &str = "RefFlow - 练习";
pub const PLAYER_DEFAULT_WIDTH: f32 = 760.0;
pub const PLAYER_DEFAULT_HEIGHT: f32 = 680.0;
pub const PLAYER_MIN_WIDTH: f32 = 260.0;
pub const PLAYER_MIN_HEIGHT: f32 = 200.0;
/// Default duration for non-sticky toast notifications.
const TOAST_LIFETIME: Duration = Duration::from_secs(3);
/// Compact thumbnail LRU ceiling kept when management modals are closed.
const IDLE_THUMB_MAX_BYTES: usize = 8 * 1024 * 1024;
const IDLE_THUMB_MAX_ENTRIES: usize = 32;

/// Currently visible modal overlay (at most one active modal stack frame at a time).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveModal {
    LibraryManager,
    MissingManager,
    HistoryManager,
    Lightbox,
    ClassEditor,
    StageFiles(usize),
    StagePicker(usize),
    QueuePreview,
    ConflictConfirm,
    PresetManager,
    UnsavedConfirm,
    StatsManager,
}

/// View mode shared by library and stage file browsers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BrowserViewMode {
    #[default]
    Flat,
    Folder,
}

/// Action deferred behind the unsaved preset changes confirmation dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingAction {
    SwitchPreset(String),
    ExitPreset,
    CreatePreset,
    ResetDefaults,
    CloseWindow,
}

/// Target field for lightweight custom keyboard text input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextInputTarget {
    PresetName,
    StatsNote(FileId),
    DurationSecs,
    FixedCount,
    BreakSecs,
    StageDuration(usize),
    StageCount(usize),
}

/// Independent UI state for the Global Library Manager (Bug #10 fix: isolated selection).
#[derive(Debug, Default)]
pub struct LibraryModalState {
    pub view_mode: BrowserViewMode,
    pub current_folder: Option<String>,
    pub page: usize,
    pub selected_ids: BTreeSet<FileId>,
    pub last_clicked_idx: Option<usize>,
    pub drag_source_id: Option<FileId>,
    pub drag_over_id: Option<FileId>,
}

/// Independent UI state for the Drawn History Manager (Bug #10 fix: isolated selection).
#[derive(Debug, Default)]
pub struct HistoryModalState {
    pub show_all: bool,
    pub selected_ids: BTreeSet<FileId>,
    pub last_clicked_idx: Option<usize>,
}

/// UI state for Stage-Specific Files Manager & Picker.
#[derive(Debug, Default)]
pub struct StageModalState {
    pub view_mode: BrowserViewMode,
    pub current_folder: Option<String>,
    pub selected_ids: BTreeSet<FileId>,
    pub drag_source_idx: Option<usize>,
    pub page: usize,
}

/// UI state for Queue Preview & Adjustment Modal.
#[derive(Debug, Default)]
pub struct QueueModalState {
    pub drag_source_idx: Option<usize>,
    pub add_picker_open: bool,
    pub picker_page: usize,
}

/// State for the fullscreen Lightbox preview (`0.1x–20x`).
pub struct LightboxState {
    pub item: Option<LibraryItem>,
    pub image: Option<Arc<RenderImage>>,
    pub load_error: Option<String>,
    pub is_loading: bool,
    pub zoom: f32,
    pub pan: (f32, f32),
    pub drag_anchor: Option<(f32, f32, f32, f32)>,
    pub generation: u64,
    pub return_modal: Option<ActiveModal>,
}

impl Default for LightboxState {
    fn default() -> Self {
        Self {
            item: None,
            image: None,
            load_error: None,
            is_loading: false,
            zoom: 1.0,
            pan: (0.0, 0.0),
            drag_anchor: None,
            generation: 0,
            return_modal: None,
        }
    }
}

/// UI state for Preset Manager modal.
#[derive(Debug, Default)]
pub struct PresetModalState {
    pub name_draft: String,
    pub use_local_history: bool,
    pub confirm_delete_id: Option<String>,
}

/// UI state for Stats Manager modal.
#[derive(Debug, Default)]
pub struct StatsModalState {
    pub editing_note_id: Option<FileId>,
    pub note_draft: String,
}

/// Player / Mini-player canvas interaction and HUD state.
pub struct CanvasState {
    pub zoom: f32,
    pub pan: (f32, f32),
    pub drag_anchor: Option<(f32, f32, f32, f32)>,
    pub context_menu_pos: Option<(f32, f32)>,
    pub hud_titlebar_visible: bool,
    pub hud_bottom_hovered: bool,
    pub titlebar_hide_task: Option<Task<()>>,
    pub milestone_flash: Option<(Milestone, Instant)>,
    pub frame_error: Option<String>,
    pub frame_loading: bool,
    pub current_frame_key: Option<String>,
    pub frame_gen: u64,
    pub current_random_flip: bool,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: (0.0, 0.0),
            drag_anchor: None,
            context_menu_pos: None,
            hud_titlebar_visible: false,
            hud_bottom_hovered: false,
            titlebar_hide_task: None,
            milestone_flash: None,
            frame_error: None,
            frame_loading: false,
            current_frame_key: None,
            frame_gen: 0,
            current_random_flip: false,
        }
    }
}

/// Completed session summary snapshot (fixes Bug #6: no double-counting after flush).
#[derive(Debug, Clone, Default)]
pub struct FinishedSummary {
    pub completed_count: usize,
    pub total_queued: usize,
    pub actual_elapsed_secs: u64,
    pub planned_total_secs: u64,
    pub is_class_mode: bool,
    /// `(1-based stage index, completed count, total count, duration secs)`.
    pub stage_breakdown: Vec<(usize, usize, usize, u32)>,
}

/// Root RefFlow application state owned by a single GPUI entity.
pub struct RefFlowApp {
    // Persistence
    pub data_path: PathBuf,
    pub data: AppData,
    pub default_library_backup: Option<Vec<LibraryItem>>,
    pub default_settings_backup: Option<Settings>,
    pub default_stages_backup: Option<Vec<ClassStage>>,
    pub data_saver: DebouncedSaver,
    pub data_save_task: Option<Task<()>>,

    // Window state (Main Setup Window + dedicated Practice Window)
    pub window_state_path: PathBuf,
    pub window_state: WindowState,
    pub main_window: Option<AnyWindowHandle>,
    pub is_always_on_top: bool,
    pub is_maximized: bool,
    pub window_save_task: Option<Task<()>>,
    pub suppress_bounds_capture_until: Option<Instant>,
    pub _bounds_sub: Subscription,

    // Dedicated Practice Window state
    pub player_window: Option<AnyWindowHandle>,
    pub player_focus_handle: FocusHandle,
    pub player_is_always_on_top: bool,
    pub player_is_maximized: bool,
    pub player_window_opening: bool,
    pub player_bounds_suppress_until: Option<Instant>,
    pub _player_bounds_sub: Option<Subscription>,
    pub lightbox_in_player: bool,

    // Mini mode restoration
    pub is_mini_mode: bool,
    pub saved_normal_rect: Option<(i32, i32, i32, i32)>,
    pub saved_normal_topmost: bool,

    // Media & bounded caches
    pub thumb_dir: PathBuf,
    pub thumb_worker: ThumbWorkerPool,
    pub thumb_lru: BoundedLruCache<String, Arc<RenderImage>>,
    pub failed_thumbs: BTreeSet<String>,
    pub requested_thumbs: BTreeSet<String>,
    pub frame_cache: FrameSlotCache<String, Arc<RenderImage>>,

    // Session & timer
    pub timer: SessionTimer,
    pub rng: Rng,
    pub session_queue: Vec<SessionItem>,
    pub pending_session_queue: Option<Vec<SessionItem>>,
    pub current_index: usize,
    pub session_drawn_indices: BTreeSet<usize>,
    pub next_stage_index: usize,
    pub finished_summary: FinishedSummary,
    pub canvas: CanvasState,

    // Preset dirty tracking
    pub current_preset_id: Option<String>,
    pub last_saved_snapshot: Option<PresetSnapshot>,
    pub pending_action: Option<PendingAction>,

    // Missing files
    pub missing_paths: BTreeSet<String>,
    pub is_relinking: bool,

    // Modals & UI helpers
    pub active_modal: Option<ActiveModal>,
    pub library_ui: LibraryModalState,
    pub history_ui: HistoryModalState,
    pub stage_ui: StageModalState,
    pub queue_ui: QueueModalState,
    pub lightbox: LightboxState,
    pub preset_ui: PresetModalState,
    pub stats_ui: StatsModalState,

    // Text input & focus
    pub focus_handle: FocusHandle,
    pub text_focus: Option<TextInputTarget>,
    pub text_draft: String,

    // Toast notification
    pub toast: Option<(String, ToastKind, Instant)>,

    // Background polling timers & subscriptions
    pub _appearance_sub: Subscription,
    pub _tick_task: Task<()>,
    pub _thumb_poll_task: Task<()>,
}

fn now_epoch_millis() -> i64 {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    i64::try_from(ms).unwrap_or(i64::MAX)
}

impl RefFlowApp {
    pub fn new(
        window_state_path: PathBuf,
        initial_window_state: WindowState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        platform::apply_dark_window_chrome(window);
        let is_always_on_top = if initial_window_state.is_always_on_top {
            platform::set_window_always_on_top(window, true)
        } else {
            false
        };
        let is_maximized = window.is_maximized();

        let data_path = default_data_path();
        let mut data: AppData = read_json_or_default::<AppData>(&data_path).sanitized();
        let mut migrated_toast: Option<String> = None;

        // First-run seamless migration from legacy Electron Chromium Local Storage (read-only copy).
        if is_app_data_effectively_empty(&data) && has_electron_leveldb(&app_data_dir()) {
            let leveldb_dir = default_electron_leveldb_dir();
            if let Ok(migrated) = migrate_from_electron_leveldb(&leveldb_dir)
                && !is_app_data_effectively_empty(&migrated)
            {
                let backup_copy_path = app_data_dir().join("RefFlow-electron-migrated-backup.json");
                let _ = export_backup_file(&backup_copy_path, &migrated);
                let _ = write_json_atomic(&data_path, &migrated);
                migrated_toast = Some(format!(
                    "已从旧版自动迁移：{} 张库素材、{} 条已画、{} 个预设",
                    migrated.library.len(),
                    migrated.drawn_history.len(),
                    migrated.presets.len(),
                ));
                data = migrated;
            }
        }
        let thumb_dir = thumbs_cache_dir();
        let thumb_worker = ThumbWorkerPool::new(thumb_dir.clone());

        // Intercept main window close to flush elapsed practice time, persist data,
        // guard unsaved presets, and close the Practice Window so the app exits cleanly.
        let main_handle = window.window_handle();
        let weak_close = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let mut allow_close = true;
            let mut player_to_close: Option<(AnyWindowHandle, bool, bool)> = None;
            let _ = weak_close.update(cx, |app, cx| {
                app.flush_active_practice_seconds();
                app.save_data_immediately();
                app.capture_and_save_window_state(window);
                if app.is_current_preset_dirty() {
                    app.pending_action = Some(PendingAction::CloseWindow);
                    app.active_modal = Some(ActiveModal::UnsavedConfirm);
                    allow_close = false;
                    cx.notify();
                    return;
                }
                if let Some(handle) = app.player_window.take() {
                    let suppress = app.is_player_bounds_capture_suppressed();
                    let was_mini = app.is_mini_mode;
                    app._player_bounds_sub = None;
                    app.player_window_opening = false;
                    app.is_mini_mode = false;
                    player_to_close = Some((handle, was_mini, suppress));
                }
            });
            if allow_close && let Some((handle, was_mini, suppress)) = player_to_close {
                let captured = cx
                    .update_window(handle, |_, pw, _| {
                        let raw = platform::get_window_rect_physical(pw);
                        let max = pw.is_maximized();
                        pw.remove_window();
                        (raw, max)
                    })
                    .ok();
                if let Some((raw, max)) = captured {
                    let _ = weak_close.update(cx, |app, _| {
                        if !suppress {
                            app.record_player_rect_raw(raw, max, was_mini);
                        }
                        app.save_window_state_now();
                    });
                }
            }
            allow_close
        });

        let bounds_sub = cx.observe_window_bounds(window, |app, window, cx| {
            app.on_window_bounds_changed(window, cx);
        });

        // 100 ms timer ticker for smooth drift-free countdowns, break alerts, and toast expiry.
        let weak_tick = cx.weak_entity();
        let tick_task = cx.spawn(async move |_weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let keep_going = weak_tick
                    .update(cx, |app, cx| {
                        app.on_timer_tick(cx);
                    })
                    .is_ok();
                if !keep_going {
                    break;
                }
            }
        });

        // 40 ms background thumbnail result poller.
        let weak_thumb = cx.weak_entity();
        let thumb_poll_task = cx.spawn(async move |_weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                let keep_going = weak_thumb
                    .update(cx, |app, cx| {
                        app.drain_thumb_results(cx);
                    })
                    .is_ok();
                if !keep_going {
                    break;
                }
            }
        });

        let appearance_sub = cx.observe_window_appearance(window, |app, window, cx| {
            app.sync_theme_for_window(window);
            cx.notify();
        });

        let focus_handle = cx.focus_handle();
        let player_focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);

        let mut app = Self {
            data_path,
            data,
            default_library_backup: None,
            default_settings_backup: None,
            default_stages_backup: None,
            data_saver: DebouncedSaver::default(),
            data_save_task: None,
            window_state_path,
            window_state: initial_window_state,
            main_window: Some(main_handle),
            is_always_on_top,
            is_maximized,
            window_save_task: None,
            suppress_bounds_capture_until: None,
            _bounds_sub: bounds_sub,
            player_window: None,
            player_focus_handle,
            player_is_always_on_top: is_always_on_top,
            player_is_maximized: false,
            player_window_opening: false,
            player_bounds_suppress_until: None,
            _player_bounds_sub: None,
            lightbox_in_player: false,
            is_mini_mode: false,
            saved_normal_rect: None,
            saved_normal_topmost: false,
            thumb_dir,
            thumb_worker,
            thumb_lru: BoundedLruCache::new(
                DEFAULT_THUMB_CACHE_MAX_BYTES,
                DEFAULT_THUMB_CACHE_MAX_ENTRIES,
            ),
            failed_thumbs: BTreeSet::new(),
            requested_thumbs: BTreeSet::new(),
            frame_cache: FrameSlotCache::new(),
            timer: SessionTimer::new(),
            rng: Rng::from_clock(),
            session_queue: Vec::new(),
            pending_session_queue: None,
            current_index: 0,
            session_drawn_indices: BTreeSet::new(),
            next_stage_index: 0,
            finished_summary: FinishedSummary::default(),
            canvas: CanvasState::default(),
            current_preset_id: None,
            last_saved_snapshot: None,
            pending_action: None,
            missing_paths: BTreeSet::new(),
            is_relinking: false,
            active_modal: None,
            library_ui: LibraryModalState::default(),
            history_ui: HistoryModalState::default(),
            stage_ui: StageModalState::default(),
            queue_ui: QueueModalState::default(),
            lightbox: LightboxState::default(),
            preset_ui: PresetModalState::default(),
            stats_ui: StatsModalState::default(),
            focus_handle,
            text_focus: None,
            text_draft: String::new(),
            toast: None,
            _appearance_sub: appearance_sub,
            _tick_task: tick_task,
            _thumb_poll_task: thumb_poll_task,
        };

        app.sync_theme_for_window(window);

        if !app.window_state.is_maximized
            && let Some(rect) = app.window_state.setup_rect
        {
            app.schedule_apply_physical_rect(main_handle, rect, false, cx);
        }

        // Run initial non-blocking existence check in background.
        app.run_missing_check(cx);
        if let Some(msg) = migrated_toast {
            app.show_toast(msg, ToastKind::Success, cx);
        }
        app
    }

    // -------------------------------------------------------------------------
    // Theme synchronization (Dark / Light / System)
    // -------------------------------------------------------------------------

    #[must_use]
    pub fn resolve_is_dark(&self, appearance: WindowAppearance) -> bool {
        match self.data.settings.theme_mode {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => matches!(
                appearance,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
        }
    }

    pub fn sync_theme_for_window(&self, window: &Window) {
        let dark = self.resolve_is_dark(window.appearance());
        theme::set_dark_mode(dark);
        platform::set_window_dark_chrome(window, dark);
    }

    pub fn cycle_theme_mode(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.data.settings.theme_mode = self.data.settings.theme_mode.next();
        self.sync_theme_for_window(window);
        let dark = theme::is_dark_mode();
        if let Some(player_handle) = self.player_window {
            cx.spawn(async move |_weak, cx| {
                let _ = cx.update_window(player_handle, |_, w, _| {
                    platform::set_window_dark_chrome(w, dark);
                });
            })
            .detach();
        }
        self.schedule_data_save(cx);
        let label = self.data.settings.theme_mode.label();
        self.show_toast(format!("已切换主题：{label}"), ToastKind::Info, cx);
    }

    // -------------------------------------------------------------------------
    // Active history & preset helpers
    // -------------------------------------------------------------------------

    #[must_use]
    pub fn active_preset(&self) -> Option<&Preset> {
        let id = self.current_preset_id.as_deref()?;
        self.data.presets.iter().find(|p| p.id == id)
    }

    #[must_use]
    pub fn active_uses_global_history(&self) -> bool {
        self.active_preset().is_none_or(|p| p.use_global_history)
    }

    #[must_use]
    pub fn active_history(&self) -> &BTreeSet<FileId> {
        if let Some(preset) = self.active_preset()
            && !preset.use_global_history
        {
            return &preset.local_history;
        }
        &self.data.drawn_history
    }

    #[must_use]
    pub fn active_history_cloned(&self) -> BTreeSet<FileId> {
        self.active_history().clone()
    }

    pub fn active_history_mut(&mut self) -> &mut BTreeSet<FileId> {
        if let Some(id) = self.current_preset_id.clone()
            && let Some(pos) = self
                .data
                .presets
                .iter()
                .position(|p| p.id == id && !p.use_global_history)
        {
            return &mut self.data.presets[pos].local_history;
        }
        &mut self.data.drawn_history
    }

    #[must_use]
    pub fn current_snapshot(&self) -> PresetSnapshot {
        PresetSnapshot::capture(
            &self.data.settings,
            &self.data.class_stages,
            self.active_history(),
            &self.data.library,
        )
    }

    #[must_use]
    pub fn is_current_preset_dirty(&self) -> bool {
        if self.current_preset_id.is_none() {
            return false;
        }
        let current = self.current_snapshot();
        has_unsaved_changes(self.last_saved_snapshot.as_ref(), &current)
    }

    #[must_use]
    pub fn phase(&self) -> SessionPhase {
        self.timer.phase()
    }

    #[must_use]
    pub fn is_in_session(&self) -> bool {
        matches!(
            self.timer.phase(),
            SessionPhase::Playing | SessionPhase::Paused | SessionPhase::StageBreak
        )
    }

    #[must_use]
    pub fn current_session_item(&self) -> Option<&SessionItem> {
        self.session_queue.get(self.current_index)
    }

    #[must_use]
    pub fn current_frame_image(&self) -> Option<Arc<RenderImage>> {
        let key = self.canvas.current_frame_key.as_ref()?;
        self.frame_cache.get(key).cloned()
    }

    #[must_use]
    pub fn effective_flip_horizontal(&self) -> bool {
        self.data.settings.flip_horizontal ^ self.canvas.current_random_flip
    }

    #[must_use]
    pub fn global_folder_label(&self) -> String {
        if self.data.library.is_empty() {
            return "未导入素材".to_string();
        }
        let first = self.data.library[0].group_name.as_str();
        if self.data.library.iter().all(|f| f.group_name == first) {
            first.to_string()
        } else {
            "Mixed Sources".to_string()
        }
    }

    #[must_use]
    pub fn estimated_session_label(&self) -> String {
        if self.data.settings.is_class_mode {
            let secs = estimated_total_seconds(&self.data.class_stages);
            refflow_core::format_duration_human(secs)
        } else if self.data.settings.is_infinite_duration() {
            "∞ / 张".to_string()
        } else {
            let count = if self.data.settings.count > 0 {
                u64::from(self.data.settings.count)
            } else {
                self.data.library.len() as u64
            };
            refflow_core::format_duration_human(
                count.saturating_mul(u64::from(self.data.settings.duration)),
            )
        }
    }

    #[must_use]
    pub fn missing_count(&self) -> usize {
        self.missing_paths.len()
    }

    pub fn is_item_missing(&self, item: &LibraryItem) -> bool {
        item.path
            .as_deref()
            .is_some_and(|p| self.missing_paths.contains(p))
    }

    // -------------------------------------------------------------------------
    // Toast & Modal lifecycle
    // -------------------------------------------------------------------------

    pub fn show_toast(
        &mut self,
        message: impl Into<String>,
        kind: ToastKind,
        cx: &mut Context<Self>,
    ) {
        self.toast = Some((message.into(), kind, Instant::now() + TOAST_LIFETIME));
        cx.notify();
    }

    pub fn open_modal(&mut self, modal: ActiveModal, cx: &mut Context<Self>) {
        self.canvas.context_menu_pos = None;
        if !matches!(modal, ActiveModal::Lightbox) {
            self.lightbox_in_player = false;
        }
        self.active_modal = Some(modal);
        cx.notify();
    }

    pub fn close_modal(&mut self, cx: &mut Context<Self>) {
        let prev = self.active_modal.take();
        self.text_focus = None;
        self.text_draft.clear();
        self.preset_ui.confirm_delete_id = None;
        self.stats_ui.editing_note_id = None;
        self.library_ui.drag_source_id = None;
        self.library_ui.drag_over_id = None;
        self.stage_ui.drag_source_idx = None;
        self.queue_ui.drag_source_idx = None;
        self.queue_ui.add_picker_open = false;

        if matches!(prev, Some(ActiveModal::Lightbox)) {
            let return_to = self.lightbox.return_modal.take();
            self.lightbox_in_player = false;
            self.lightbox.image = None;
            self.lightbox.item = None;
            self.lightbox.load_error = None;
            self.lightbox.drag_anchor = None;
            self.active_modal = return_to;
        }

        // Proactively trim thumbnail memory when leaving gallery modals (AGENTS.md red line #2).
        if self.active_modal.is_none() {
            self.thumb_lru
                .shrink_to_limits(IDLE_THUMB_MAX_BYTES, IDLE_THUMB_MAX_ENTRIES);
        }
        cx.notify();
    }

    // -------------------------------------------------------------------------
    // Persistence & Window State
    // -------------------------------------------------------------------------

    pub fn schedule_data_save(&mut self, cx: &mut Context<Self>) {
        self.data_saver.mark_dirty(Instant::now());
        let delay = self.data_saver.delay();
        self.data_save_task = Some(cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(delay).await;
            let _ = weak.update(cx, |app, _cx| {
                if app.data_saver.take_due(Instant::now()) {
                    app.persist_app_data_now();
                }
            });
        }));
    }

    pub fn save_data_immediately(&mut self) {
        self.data_saver.flush();
        self.data_save_task = None;
        self.persist_app_data_now();
    }

    fn persist_app_data_now(&self) {
        let mut to_save = self.data.clone();
        // When a preset is active, keep the default library/settings/stages on disk untouched.
        if self.current_preset_id.is_some() {
            if let Some(lib) = &self.default_library_backup {
                to_save.library = lib.clone();
            }
            if let Some(s) = &self.default_settings_backup {
                to_save.settings = s.clone();
            }
            if let Some(st) = &self.default_stages_backup {
                to_save.class_stages = st.clone();
            }
        }
        to_save.last_active_preset_id = None;
        let _ = write_json_atomic(&self.data_path, &to_save.sanitized());
    }

    fn is_valid_physical_rect(rect: PhysicalRect) -> bool {
        // Ignore minimized/degenerate rects reported by Win32 (e.g., -32000, -32000).
        rect.width >= 100 && rect.height >= 100 && rect.x > -20_000 && rect.y > -20_000
    }

    fn is_bounds_capture_suppressed(&mut self) -> bool {
        if let Some(until) = self.suppress_bounds_capture_until {
            if Instant::now() < until {
                return true;
            }
            self.suppress_bounds_capture_until = None;
        }
        false
    }

    fn is_player_bounds_capture_suppressed(&mut self) -> bool {
        if let Some(until) = self.player_bounds_suppress_until {
            if Instant::now() < until {
                return true;
            }
            self.player_bounds_suppress_until = None;
        }
        false
    }

    /// Schedules a Win32 `SetWindowPos` call asynchronously between GPUI frames so
    /// re-entrant `WM_SIZE` events never get dropped while a `Window` borrow is active,
    /// then explicitly calls `window.bounds_changed(cx)` so viewport and D3D11 SwapChain
    /// stay 100% synchronized.
    fn schedule_apply_physical_rect(
        &mut self,
        handle: AnyWindowHandle,
        rect: PhysicalRect,
        is_player: bool,
        cx: &mut Context<Self>,
    ) {
        let until = Some(Instant::now() + Duration::from_millis(250));
        if is_player {
            self.player_bounds_suppress_until = until;
        } else {
            self.suppress_bounds_capture_until = until;
        }
        let (x, y, w, h) = rect.to_tuple();
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(16))
                .await;
            let _ = weak.update(cx, |app, _cx| {
                let refreshed = Some(Instant::now() + Duration::from_millis(250));
                if is_player {
                    app.player_bounds_suppress_until = refreshed;
                } else {
                    app.suppress_bounds_capture_until = refreshed;
                }
            });
            let _ = cx.update_window(handle, |_, window, cx| {
                if platform::set_window_rect_physical(window, x, y, w, h) {
                    window.bounds_changed(cx);
                }
            });
            let _ = weak.update(cx, |_app, cx| {
                cx.notify();
            });
        })
        .detach();
    }

    fn save_window_state_now(&mut self) {
        self.window_save_task = None;
        let state = self.window_state.clone().sanitized();
        self.window_state = state.clone();
        let _ = save_window_state(&self.window_state_path, &state);
    }

    fn record_player_rect_raw(
        &mut self,
        raw: Option<(i32, i32, i32, i32)>,
        is_maximized: bool,
        is_mini: bool,
    ) {
        let Some(raw) = raw else {
            return;
        };
        let rect = PhysicalRect::from_tuple(raw);
        if !Self::is_valid_physical_rect(rect) {
            return;
        }
        if is_mini {
            self.window_state.mini_rect = Some(rect);
        } else {
            self.player_is_maximized = is_maximized;
            if !is_maximized {
                self.window_state.player_rect = Some(rect);
            }
        }
    }

    fn on_window_bounds_changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.is_maximized = window.is_maximized();
        if self.is_bounds_capture_suppressed() {
            cx.notify();
            return;
        }
        self.schedule_window_state_save(window, cx);
        cx.notify();
    }

    fn on_player_bounds_changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.is_mini_mode {
            self.player_is_maximized = window.is_maximized();
        }
        if self.is_player_bounds_capture_suppressed() {
            cx.notify();
            return;
        }
        self.schedule_player_window_state_save(window, cx);
        cx.notify();
    }

    fn capture_current_mode_bounds(&mut self, window: &Window) {
        let Some(raw) = platform::get_window_rect_physical(window) else {
            return;
        };
        let rect = PhysicalRect::from_tuple(raw);
        if !Self::is_valid_physical_rect(rect) {
            return;
        }

        let is_maximized = window.is_maximized();
        self.is_maximized = is_maximized;
        self.window_state.is_always_on_top = self.is_always_on_top;
        self.window_state.is_maximized = is_maximized;
        if !is_maximized {
            self.window_state.setup_rect = Some(rect);
            let restore_bounds = window.window_bounds().get_bounds();
            self.window_state.x = Some(f32::from(restore_bounds.origin.x));
            self.window_state.y = Some(f32::from(restore_bounds.origin.y));
            self.window_state.width = f32::from(restore_bounds.size.width);
            self.window_state.height = f32::from(restore_bounds.size.height);
        }
    }

    fn capture_player_bounds(&mut self, window: &Window) {
        let raw = platform::get_window_rect_physical(window);
        self.record_player_rect_raw(raw, window.is_maximized(), self.is_mini_mode);
    }

    pub fn capture_and_save_window_state(&mut self, window: &Window) {
        if self.player_window == Some(window.window_handle()) {
            self.capture_and_save_player_window_state(window);
            return;
        }
        self.window_state.is_always_on_top = self.is_always_on_top;
        if !self.is_bounds_capture_suppressed() {
            self.capture_current_mode_bounds(window);
        }
        self.save_window_state_now();
    }

    pub fn capture_and_save_player_window_state(&mut self, window: &Window) {
        if !self.is_player_bounds_capture_suppressed() {
            self.capture_player_bounds(window);
        }
        self.save_window_state_now();
    }

    fn schedule_window_state_save(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.capture_current_mode_bounds(window);
        let state = self.window_state.clone().sanitized();
        self.window_state = state.clone();
        let path = self.window_state_path.clone();
        self.window_save_task = Some(cx.spawn(async move |_weak, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            let _ = save_window_state(&path, &state);
        }));
    }

    fn schedule_player_window_state_save(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.capture_player_bounds(window);
        let state = self.window_state.clone().sanitized();
        self.window_state = state.clone();
        let path = self.window_state_path.clone();
        self.window_save_task = Some(cx.spawn(async move |_weak, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            let _ = save_window_state(&path, &state);
        }));
    }

    pub fn toggle_pin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = !self.is_always_on_top;
        if platform::set_window_always_on_top(window, target) {
            self.is_always_on_top = target;
            self.capture_and_save_window_state(window);
            cx.notify();
        }
    }

    pub fn toggle_player_pin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = !self.player_is_always_on_top;
        if platform::set_window_always_on_top(window, target) {
            self.player_is_always_on_top = target;
            cx.notify();
        }
    }

    fn close_player_window_for_exit(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self.player_window.take() else {
            return;
        };
        let suppress = self.is_player_bounds_capture_suppressed();
        let was_mini = self.is_mini_mode;
        self._player_bounds_sub = None;
        self.player_window_opening = false;
        self.is_mini_mode = false;
        if let Ok((raw, max)) = cx.update_window(handle, |_, pw, _| {
            let raw = platform::get_window_rect_physical(pw);
            let max = pw.is_maximized();
            pw.remove_window();
            (raw, max)
        }) {
            if !suppress {
                self.record_player_rect_raw(raw, max, was_mini);
            }
            self.save_window_state_now();
        }
    }

    pub fn request_close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.player_window == Some(window.window_handle()) {
            self.stop_session_to_setup(window, cx);
            return;
        }
        self.flush_active_practice_seconds();
        self.save_data_immediately();
        self.capture_and_save_window_state(window);
        if self.is_current_preset_dirty() {
            self.pending_action = Some(PendingAction::CloseWindow);
            self.active_modal = Some(ActiveModal::UnsavedConfirm);
            cx.notify();
            return;
        }
        self.close_player_window_for_exit(cx);
        window.remove_window();
    }

    pub fn request_close_player_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_session_to_setup(window, cx);
    }

    fn clear_session_player_state(&mut self) {
        self.is_mini_mode = false;
        self.saved_normal_rect = None;
        self.player_is_maximized = false;
        self.frame_cache.clear();
        self.canvas.current_frame_key = None;
        self.canvas.context_menu_pos = None;
        self.canvas.hud_titlebar_visible = false;
        if self.lightbox_in_player {
            self.lightbox_in_player = false;
            if matches!(self.active_modal, Some(ActiveModal::Lightbox)) {
                let return_to = self.lightbox.return_modal.take();
                self.lightbox.image = None;
                self.lightbox.item = None;
                self.lightbox.load_error = None;
                self.lightbox.drag_anchor = None;
                self.active_modal = return_to;
            }
        }
    }

    pub fn handle_player_window_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.capture_and_save_player_window_state(window);
        self.player_window = None;
        self._player_bounds_sub = None;
        self.player_window_opening = false;
        if self.is_in_session() {
            let delta = self.timer.stop_to_setup(Instant::now());
            if delta > 0 {
                let today = platform::local_today_date_key();
                record_daily_seconds(&mut self.data, &today, delta);
            }
        }
        self.clear_session_player_state();
        self.save_data_immediately();
        cx.notify();
    }

    pub fn open_or_focus_player_window(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.player_window {
            if cx
                .update_window(handle, |_, w, _| w.activate_window())
                .is_ok()
            {
                return;
            }
            self.player_window = None;
            self._player_bounds_sub = None;
        }
        if self.player_window_opening {
            return;
        }
        self.player_window_opening = true;

        let initial_topmost = self.is_always_on_top;
        self.player_is_always_on_top = initial_topmost;
        self.player_is_maximized = false;

        let player_bounds = WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(PLAYER_DEFAULT_WIDTH), px(PLAYER_DEFAULT_HEIGHT)),
            cx,
        ));
        let options = WindowOptions {
            window_bounds: Some(player_bounds),
            titlebar: Some(TitlebarOptions {
                title: Some(PLAYER_WINDOW_TITLE.into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            is_resizable: true,
            is_minimizable: true,
            window_min_size: Some(size(px(PLAYER_MIN_WIDTH), px(PLAYER_MIN_HEIGHT))),
            app_id: Some("com.yuebai.refflow".into()),
            ..Default::default()
        };

        let app_entity = cx.entity();
        let saved_player_rect = self.window_state.player_rect;
        let player_focus_handle = self.player_focus_handle.clone();
        let weak_for_task = cx.weak_entity();
        let open_task = cx.open_window(options, move |window, cx| {
            platform::set_window_dark_chrome(window, theme::is_dark_mode());
            let applied_topmost = if initial_topmost {
                platform::set_window_always_on_top(window, true)
            } else {
                false
            };
            player_focus_handle.focus(window, cx);

            let weak_close = app_entity.downgrade();
            window.on_window_should_close(cx, move |window, cx| {
                let _ = weak_close.update(cx, |app, cx| {
                    app.handle_player_window_closed(window, cx);
                });
                true
            });

            let handle = window.window_handle();
            app_entity.update(cx, |app, cx| {
                if !app.is_in_session() {
                    app.player_window_opening = false;
                    return;
                }
                app.player_window = Some(handle);
                app.player_window_opening = false;
                app.player_is_always_on_top = applied_topmost;
                app.player_is_maximized = window.is_maximized();
                app._player_bounds_sub =
                    Some(cx.observe_window_bounds(window, |app, window, cx| {
                        app.on_player_bounds_changed(window, cx);
                    }));
                if let Some(rect) = saved_player_rect {
                    app.schedule_apply_physical_rect(handle, rect, true, cx);
                }
                cx.notify();
            });

            app_entity
        });

        cx.spawn(async move |_weak, cx| match open_task.await {
            Ok(win_handle) => {
                let any_handle: AnyWindowHandle = win_handle.into();
                let should_close = weak_for_task
                    .update(cx, |app, _| {
                        app.player_window_opening = false;
                        !app.is_in_session() && app.player_window != Some(any_handle)
                    })
                    .unwrap_or(true);
                if should_close {
                    let _ = cx.update_window(any_handle, |_, w, _| w.remove_window());
                }
            }
            Err(err) => {
                eprintln!("Failed to open RefFlow practice window: {err:#}");
                let _ = weak_for_task.update(cx, |app, cx| {
                    app.player_window_opening = false;
                    app.show_toast("无法打开练习窗口", ToastKind::Warning, cx);
                });
            }
        })
        .detach();
    }

    pub fn focus_player_window(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.player_window {
            if cx
                .update_window(handle, |_, w, _| w.activate_window())
                .is_ok()
            {
                return;
            }
            self.player_window = None;
            self._player_bounds_sub = None;
        }
        if self.is_in_session() {
            self.open_or_focus_player_window(cx);
        }
    }

    // -------------------------------------------------------------------------
    // Thumbnail pipeline (bounded LRU + background pool)
    // -------------------------------------------------------------------------

    pub fn thumbnail_for(&mut self, item: &LibraryItem) -> Option<Arc<RenderImage>> {
        let key = compute_thumb_key(
            &item.id,
            item.path.as_deref(),
            item.size,
            item.last_modified,
        );
        if let Some(img) = self.thumb_lru.get(&key) {
            return Some(img.clone());
        }
        if self.failed_thumbs.contains(&key) {
            return None;
        }
        if let Some(path) = item.path.as_deref()
            && !self.requested_thumbs.contains(&key)
        {
            let req = ThumbRequest {
                thumb_key: key.clone(),
                source_path: PathBuf::from(path),
            };
            if self.thumb_worker.enqueue(req) {
                self.requested_thumbs.insert(key);
            }
        }
        None
    }

    pub fn is_thumb_failed(&self, item: &LibraryItem) -> bool {
        let key = compute_thumb_key(
            &item.id,
            item.path.as_deref(),
            item.size,
            item.last_modified,
        );
        self.failed_thumbs.contains(&key)
    }

    fn drain_thumb_results(&mut self, cx: &mut Context<Self>) {
        let results = self.thumb_worker.poll_results();
        if results.is_empty() {
            return;
        }
        let mut changed = false;
        for res in results {
            self.requested_thumbs.remove(&res.thumb_key);
            match res.result {
                Ok(decoded) => {
                    let bytes = decoded.byte_size();
                    let img = decoded.to_render_image();
                    self.thumb_lru.insert(res.thumb_key, img, bytes);
                    changed = true;
                }
                Err(_) => {
                    self.failed_thumbs.insert(res.thumb_key);
                    changed = true;
                }
            }
        }
        if changed {
            cx.notify();
        }
    }

    // -------------------------------------------------------------------------
    // Full-res Frame Loading & Prefetch (max 2 frames resident!)
    // -------------------------------------------------------------------------

    fn frame_cache_key(item: &LibraryItem, grayscale: bool, flip_h: bool) -> String {
        format!(
            "{}|g={}|h={}",
            item.id,
            u8::from(grayscale),
            u8::from(flip_h)
        )
    }

    pub fn load_current_frame(&mut self, cx: &mut Context<Self>) {
        let Some(session_item) = self.session_queue.get(self.current_index).cloned() else {
            self.canvas.current_frame_key = None;
            self.canvas.frame_error = Some("队列为空".to_string());
            self.canvas.frame_loading = false;
            self.frame_cache.clear();
            cx.notify();
            return;
        };

        let grayscale = self.data.settings.grayscale;
        let flip_h = self.effective_flip_horizontal();
        let key = Self::frame_cache_key(&session_item.file, grayscale, flip_h);
        self.canvas.current_frame_key = Some(key.clone());
        self.canvas.frame_error = None;

        if self.frame_cache.advance_to(&key) {
            self.canvas.frame_loading = false;
            self.prefetch_next_frame(cx);
            cx.notify();
            return;
        }

        let Some(path_str) = session_item.file.path.clone() else {
            self.canvas.frame_error = Some("文件路径无效".to_string());
            self.canvas.frame_loading = false;
            cx.notify();
            return;
        };

        self.canvas.frame_gen = self.canvas.frame_gen.wrapping_add(1);
        let generation = self.canvas.frame_gen;
        self.canvas.frame_loading = true;
        let path = PathBuf::from(path_str);

        cx.spawn(async move |weak, cx| {
            let decoded = cx
                .background_executor()
                .spawn(async move { decode_for_display_opts(&path, grayscale, flip_h) })
                .await;
            let _ = weak.update(cx, |app, cx| {
                if app.canvas.frame_gen != generation {
                    return;
                }
                app.canvas.frame_loading = false;
                match decoded {
                    Ok(img) => {
                        app.frame_cache.set_current(key, img.to_render_image());
                        app.canvas.frame_error = None;
                        app.prefetch_next_frame(cx);
                    }
                    Err(err) => {
                        app.canvas.frame_error = Some(format!("图片加载失败: {err}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn prefetch_next_frame(&mut self, cx: &mut Context<Self>) {
        // Only prefetch when random flip is off so the prefetched frame transform always hits cleanly.
        if self.data.settings.random_flip {
            return;
        }
        let Some(next_item) = self.session_queue.get(self.current_index + 1).cloned() else {
            return;
        };
        let grayscale = self.data.settings.grayscale;
        let flip_h = self.data.settings.flip_horizontal;
        let key = Self::frame_cache_key(&next_item.file, grayscale, flip_h);
        if self.frame_cache.get(&key).is_some() {
            return;
        }
        let Some(path_str) = next_item.file.path else {
            return;
        };
        let path = PathBuf::from(path_str);
        let expected_index = self.current_index;
        cx.spawn(async move |weak, cx| {
            let decoded = cx
                .background_executor()
                .spawn(async move { decode_for_display_opts(&path, grayscale, flip_h) })
                .await;
            if let Ok(img) = decoded {
                let _ = weak.update(cx, |app, _cx| {
                    if app.current_index == expected_index
                        && app.data.settings.grayscale == grayscale
                        && app.data.settings.flip_horizontal == flip_h
                    {
                        app.frame_cache.set_prefetch(key, img.to_render_image());
                    }
                });
            }
        })
        .detach();
    }

    // -------------------------------------------------------------------------
    // Lightbox preview
    // -------------------------------------------------------------------------

    pub fn open_lightbox(&mut self, item: LibraryItem, cx: &mut Context<Self>) {
        let prev_modal = if matches!(self.active_modal, Some(ActiveModal::Lightbox)) {
            self.lightbox.return_modal.clone()
        } else {
            self.lightbox_in_player = self.player_window.is_some() && self.active_modal.is_none();
            self.active_modal.clone()
        };
        self.lightbox.generation = self.lightbox.generation.wrapping_add(1);
        let generation = self.lightbox.generation;
        self.lightbox.item = Some(item.clone());
        self.lightbox.image = None;
        self.lightbox.load_error = None;
        self.lightbox.is_loading = true;
        self.lightbox.zoom = 1.0;
        self.lightbox.pan = (0.0, 0.0);
        self.lightbox.drag_anchor = None;
        self.lightbox.return_modal = prev_modal;
        self.active_modal = Some(ActiveModal::Lightbox);
        cx.notify();

        let Some(path_str) = item.path else {
            self.lightbox.is_loading = false;
            self.lightbox.load_error = Some("文件路径不存在".to_string());
            return;
        };
        let path = PathBuf::from(path_str);
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { decode_for_display_opts(&path, false, false) })
                .await;
            let _ = weak.update(cx, |app, cx| {
                if app.lightbox.generation != generation {
                    return;
                }
                app.lightbox.is_loading = false;
                match res {
                    Ok(img) => app.lightbox.image = Some(img.to_render_image()),
                    Err(e) => app.lightbox.load_error = Some(format!("加载失败: {e}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    // -------------------------------------------------------------------------
    // File Scanning, Importing, Missing Check & BFS Relink
    // -------------------------------------------------------------------------

    pub fn import_paths(
        &mut self,
        paths: Vec<PathBuf>,
        stage_idx: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() {
            return;
        }
        cx.spawn(async move |weak, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { scan_inputs(&paths) })
                .await;
            let _ = weak.update(cx, |app, cx| {
                let scanned_count = result.items.len();
                if scanned_count == 0 {
                    app.show_toast("未找到支持的图片文件", ToastKind::Warning, cx);
                    return;
                }
                let added_global = merge_into_library(&mut app.data.library, result.items.clone());
                let mut msg = if let Some(idx) = stage_idx {
                    if let Some(stage) = app.data.class_stages.get_mut(idx) {
                        let added_stage = merge_into_library(&mut stage.stage_files, result.items);
                        format!(
                            "已添加 {added_stage} 张至阶段 {}（库新增 {added_global} 张）",
                            idx + 1
                        )
                    } else {
                        format!("已导入 {added_global} 张新图片")
                    }
                } else {
                    format!("已导入 {added_global} 张新图片")
                };
                if result.skipped_count > 0 {
                    msg.push_str(&format!("，跳过 {} 项", result.skipped_count));
                }
                app.schedule_data_save(cx);
                app.run_missing_check(cx);
                app.show_toast(msg, ToastKind::Success, cx);
            });
        })
        .detach();
    }

    pub fn prompt_pick_files(&mut self, stage_idx: Option<usize>, cx: &mut Context<Self>) {
        let exts = refflow_core::SUPPORTED_EXTENSIONS;
        cx.spawn(async move |weak, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    rfd::FileDialog::new()
                        .set_title("选择参考图片")
                        .add_filter("图片文件", exts)
                        .pick_files()
                })
                .await;
            if let Some(files) = picked {
                let _ = weak.update(cx, |app, cx| {
                    app.import_paths(files, stage_idx, cx);
                });
            }
        })
        .detach();
    }

    pub fn prompt_pick_folder(&mut self, stage_idx: Option<usize>, cx: &mut Context<Self>) {
        cx.spawn(async move |weak, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    rfd::FileDialog::new()
                        .set_title("选择图片文件夹（递归扫描）")
                        .pick_folder()
                })
                .await;
            if let Some(dir) = picked {
                let _ = weak.update(cx, |app, cx| {
                    app.import_paths(vec![dir], stage_idx, cx);
                });
            }
        })
        .detach();
    }

    pub fn run_missing_check(&mut self, cx: &mut Context<Self>) {
        let paths: Vec<String> = self
            .data
            .library
            .iter()
            .filter_map(|item| item.path.clone())
            .collect();
        if paths.is_empty() {
            self.missing_paths.clear();
            return;
        }
        cx.spawn(async move |weak, cx| {
            let exists = cx
                .background_executor()
                .spawn(async move { check_files_exist(&paths) })
                .await;
            let _ = weak.update(cx, |app, cx| {
                let mut missing = BTreeSet::new();
                for (item, ok) in app
                    .data
                    .library
                    .iter()
                    .filter_map(|i| i.path.as_ref())
                    .zip(exists)
                {
                    if !ok {
                        missing.insert(item.clone());
                    }
                }
                app.missing_paths = missing;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn prompt_relink_missing(&mut self, cx: &mut Context<Self>) {
        if self.is_relinking {
            return;
        }
        self.is_relinking = true;
        cx.notify();
        cx.spawn(async move |weak, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    rfd::FileDialog::new()
                        .set_title("选择包含已移动图片的新根目录")
                        .pick_folder()
                })
                .await;
            let Some(root) = picked else {
                let _ = weak.update(cx, |app, cx| {
                    app.is_relinking = false;
                    cx.notify();
                });
                return;
            };
            let snapshot = weak.update(cx, |app, _cx| app.data.clone()).ok();
            let Some(mut data_copy) = snapshot else {
                return;
            };
            let report = cx
                .background_executor()
                .spawn(async move {
                    let r = relink_app_data(&mut data_copy, &root, DEFAULT_BFS_MAX_DEPTH);
                    (data_copy, r)
                })
                .await;
            let _ = weak.update(cx, |app, cx| {
                app.data = report.0;
                app.is_relinking = false;
                app.failed_thumbs.clear();
                app.schedule_data_save(cx);
                app.run_missing_check(cx);
                let msg = format!(
                    "重定位完成：已恢复 {} 项，仍丢失 {} 项",
                    report.1.relinked_count, report.1.still_missing_count
                );
                app.show_toast(
                    msg,
                    if report.1.relinked_count > 0 {
                        ToastKind::Success
                    } else {
                        ToastKind::Warning
                    },
                    cx,
                );
            });
        })
        .detach();
    }

    pub fn remove_missing_from_library(&mut self, cx: &mut Context<Self>) {
        let before = self.data.library.len();
        self.data.library.retain(|item| {
            !item
                .path
                .as_deref()
                .is_some_and(|p| self.missing_paths.contains(p))
        });
        let removed = before.saturating_sub(self.data.library.len());
        self.missing_paths.clear();
        self.schedule_data_save(cx);
        self.show_toast(
            format!("已从素材库移除 {removed} 个丢失索引（未删除磁盘文件）"),
            ToastKind::Info,
            cx,
        );
    }

    pub fn remove_single_library_item(&mut self, id: &str, cx: &mut Context<Self>) {
        self.data.library.retain(|item| item.id != id);
        self.library_ui.selected_ids.remove(id);
        self.schedule_data_save(cx);
        self.run_missing_check(cx);
        cx.notify();
    }

    pub fn reveal_item_in_folder(&mut self, path: &str, cx: &mut Context<Self>) {
        if !platform::show_item_in_folder(Path::new(path)) {
            self.show_toast("无法打开资源管理器", ToastKind::Error, cx);
        }
    }

    pub fn copy_item_image(&mut self, path: &str, cx: &mut Context<Self>) {
        let pb = PathBuf::from(path);
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let img =
                        decode_for_display_opts(&pb, false, false).map_err(|e| e.to_string())?;
                    platform::copy_rgba_to_clipboard(img.width, img.height, &img.rgba)
                        .map_err(|e| e.to_string())
                })
                .await;
            let _ = weak.update(cx, |app, cx| match res {
                Ok(()) => app.show_toast("已复制原图到剪贴板", ToastKind::Success, cx),
                Err(e) => app.show_toast(format!("复制失败: {e}"), ToastKind::Error, cx),
            });
        })
        .detach();
    }

    // -------------------------------------------------------------------------
    // Backup v2 Export / Import
    // -------------------------------------------------------------------------

    pub fn prompt_export_backup(&mut self, cx: &mut Context<Self>) {
        let today = platform::local_today_date_key();
        let data_clone = self.data.clone();
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let path = rfd::FileDialog::new()
                        .set_title("导出 RefFlow Backup v2")
                        .set_file_name(format!("RefFlow-backup-{today}.json"))
                        .add_filter("JSON 备份", &["json"])
                        .save_file()?;
                    Some((path.clone(), export_backup_file(&path, &data_clone)))
                })
                .await;
            if let Some((path, outcome)) = res {
                let _ = weak.update(cx, |app, cx| match outcome {
                    Ok(()) => app.show_toast(
                        format!(
                            "已导出备份: {}",
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ),
                        ToastKind::Success,
                        cx,
                    ),
                    Err(e) => app.show_toast(format!("导出失败: {e}"), ToastKind::Error, cx),
                });
            }
        })
        .detach();
    }

    pub fn prompt_import_backup(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |weak, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let path = rfd::FileDialog::new()
                        .set_title("导入 RefFlow / Electron Backup v2")
                        .add_filter("JSON 备份", &["json"])
                        .pick_file()?;
                    Some(import_backup_file(&path))
                })
                .await;
            if let Some(outcome) = res {
                let _ = weak.update(cx, |app, cx| match outcome {
                    Ok(imported) => {
                        app.current_preset_id = None;
                        app.last_saved_snapshot = None;
                        app.default_library_backup = None;
                        app.default_settings_backup = None;
                        app.default_stages_backup = None;
                        app.data = imported;
                        app.failed_thumbs.clear();
                        app.requested_thumbs.clear();
                        app.save_data_immediately();
                        app.run_missing_check(cx);
                        app.show_toast("备份导入成功", ToastKind::Success, cx);
                    }
                    Err(e) => app.show_toast(format!("导入失败: {e}"), ToastKind::Error, cx),
                });
            }
        })
        .detach();
    }

    // -------------------------------------------------------------------------
    // Library & History Selection + Batch Actions
    // -------------------------------------------------------------------------

    pub fn toggle_drawn_for_item(&mut self, item: &LibraryItem, cx: &mut Context<Self>) {
        let id = item.id.clone();
        let is_drawn = self.active_history().contains(&id);
        if is_drawn {
            self.active_history_mut().remove(&id);
        } else {
            let today = platform::local_today_date_key();
            let now_ms = now_epoch_millis();
            let use_global = self.active_uses_global_history();
            let preset_id = self.current_preset_id.clone();
            record_practice(
                &mut self.data,
                item,
                &today,
                now_ms,
                use_global,
                preset_id.as_deref(),
            );
        }
        self.schedule_data_save(cx);
        cx.notify();
    }

    pub fn batch_set_library_drawn(&mut self, mark_drawn: bool, cx: &mut Context<Self>) {
        let ids: Vec<FileId> = self.library_ui.selected_ids.iter().cloned().collect();
        if ids.is_empty() {
            return;
        }
        let today = platform::local_today_date_key();
        let now_ms = now_epoch_millis();
        let use_global = self.active_uses_global_history();
        let preset_id = self.current_preset_id.clone();
        let items: Vec<LibraryItem> = self
            .data
            .library
            .iter()
            .filter(|i| self.library_ui.selected_ids.contains(&i.id))
            .cloned()
            .collect();
        for item in &items {
            if mark_drawn {
                if !self.active_history().contains(&item.id) {
                    record_practice(
                        &mut self.data,
                        item,
                        &today,
                        now_ms,
                        use_global,
                        preset_id.as_deref(),
                    );
                }
            } else {
                self.active_history_mut().remove(&item.id);
            }
        }
        self.schedule_data_save(cx);
        self.show_toast(
            if mark_drawn {
                format!("已标记 {} 张为已画", items.len())
            } else {
                format!("已取消 {} 张的已画标记", items.len())
            },
            ToastKind::Success,
            cx,
        );
    }

    pub fn batch_remove_library_selected(&mut self, cx: &mut Context<Self>) {
        let removed = self.library_ui.selected_ids.len();
        if removed == 0 {
            return;
        }
        let sel = self.library_ui.selected_ids.clone();
        self.data.library.retain(|item| !sel.contains(&item.id));
        self.library_ui.selected_ids.clear();
        self.library_ui.last_clicked_idx = None;
        self.schedule_data_save(cx);
        self.run_missing_check(cx);
        self.show_toast(format!("已移出 {removed} 张素材"), ToastKind::Info, cx);
    }

    pub fn reorder_library_item(&mut self, from_id: &str, to_id: &str, cx: &mut Context<Self>) {
        if from_id == to_id {
            return;
        }
        let Some(to_idx) = self.data.library.iter().position(|i| i.id == to_id) else {
            return;
        };
        let moving_ids: BTreeSet<FileId> = if self.library_ui.selected_ids.contains(from_id) {
            self.library_ui.selected_ids.clone()
        } else {
            BTreeSet::from([from_id.to_string()])
        };
        let mut moved = Vec::new();
        let mut kept = Vec::new();
        let mut insert_at = to_idx;
        for (idx, item) in self.data.library.drain(..).enumerate() {
            if moving_ids.contains(&item.id) {
                if idx < to_idx {
                    insert_at = insert_at.saturating_sub(1);
                }
                moved.push(item);
            } else {
                kept.push(item);
            }
        }
        let insert_at = insert_at.min(kept.len());
        kept.splice(insert_at..insert_at, moved);
        self.data.library = kept;
        self.schedule_data_save(cx);
        cx.notify();
    }

    pub fn batch_undraw_history_selected(&mut self, cx: &mut Context<Self>) {
        let sel = std::mem::take(&mut self.history_ui.selected_ids);
        if sel.is_empty() {
            return;
        }
        let hist = self.active_history_mut();
        for id in &sel {
            hist.remove(id);
        }
        self.history_ui.last_clicked_idx = None;
        self.schedule_data_save(cx);
        self.show_toast(
            format!("已取消 {} 条已画记录", sel.len()),
            ToastKind::Info,
            cx,
        );
    }

    pub fn clear_all_history_and_stats(&mut self, cx: &mut Context<Self>) {
        clear_all_practice_records(&mut self.data);
        self.history_ui.selected_ids.clear();
        self.save_data_immediately();
        self.show_toast("已清空全部练习记录、统计与备注", ToastKind::Warning, cx);
    }

    // -------------------------------------------------------------------------
    // Queue & Session Control
    // -------------------------------------------------------------------------

    pub fn build_proposed_queue(&mut self) -> Vec<SessionItem> {
        let history = self.active_history_cloned();
        generate_session_queue(
            &self.data.library,
            &self.data.class_stages,
            &self.data.settings,
            &history,
            &mut self.rng,
        )
    }

    pub fn open_queue_preview(&mut self, cx: &mut Context<Self>) {
        let q = self.build_proposed_queue();
        if q.is_empty() {
            self.show_toast("请先导入参考图片或为阶段添加素材", ToastKind::Warning, cx);
            return;
        }
        self.pending_session_queue = Some(q);
        self.active_modal = Some(ActiveModal::QueuePreview);
        cx.notify();
    }

    pub fn regenerate_queue_preview(&mut self, cx: &mut Context<Self>) {
        let q = self.build_proposed_queue();
        self.pending_session_queue = Some(q);
        cx.notify();
    }

    pub fn start_practice_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let q = self.build_proposed_queue();
        if q.is_empty() {
            self.show_toast("请先导入参考图片后再开始练习", ToastKind::Warning, cx);
            return;
        }
        if has_drawn_conflict(&q, self.active_history()) {
            // Bug #1 fix: always render the conflict confirmation modal!
            self.pending_session_queue = Some(q);
            self.active_modal = Some(ActiveModal::ConflictConfirm);
            cx.notify();
            return;
        }
        self.begin_session_with_queue(q, window, cx);
    }

    pub fn start_from_pending_queue(
        &mut self,
        strip_drawn: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut q) = self.pending_session_queue.take() else {
            return;
        };
        if strip_drawn {
            let hist = self.active_history_cloned();
            remove_drawn_from_queue(&mut q, &hist);
            if q.is_empty() {
                self.active_modal = None;
                self.show_toast(
                    "排除已画图片后队列为空，请导入新图或取消排除",
                    ToastKind::Warning,
                    cx,
                );
                return;
            }
        }
        self.begin_session_with_queue(q, window, cx);
    }

    pub fn begin_session_with_queue(
        &mut self,
        queue: Vec<SessionItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if queue.is_empty() {
            return;
        }
        if self.main_window == Some(window.window_handle()) {
            self.capture_and_save_window_state(window);
        }
        self.session_queue = queue;
        self.current_index = 0;
        self.session_drawn_indices.clear();
        self.active_modal = None;
        self.lightbox_in_player = false;
        self.canvas.context_menu_pos = None;
        self.canvas.hud_titlebar_visible = false;
        self.canvas.zoom = 1.0;
        self.canvas.pan = (0.0, 0.0);
        self.canvas.drag_anchor = None;
        self.canvas.milestone_flash = None;
        self.canvas.current_random_flip = self.data.settings.random_flip && self.rng.next_bool();

        let first_dur = self.session_queue[0].duration;
        self.timer.start_image(first_dur, Instant::now());
        self.open_or_focus_player_window(cx);
        self.load_current_frame(cx);
        cx.notify();
    }

    pub fn flush_active_practice_seconds(&mut self) {
        let delta = self.timer.take_unflushed_active_seconds(Instant::now());
        if delta > 0 {
            let today = platform::local_today_date_key();
            record_daily_seconds(&mut self.data, &today, delta);
        }
    }

    fn build_finished_summary(&self, actual_elapsed_secs: u64) -> FinishedSummary {
        let planned_total_secs: u64 = self
            .session_queue
            .iter()
            .filter(|i| i.duration < INFINITE_DURATION_SECS)
            .map(|i| u64::from(i.duration))
            .sum();
        let is_class_mode = self.session_queue.iter().any(|i| i.stage_index.is_some());
        let mut stage_map: BTreeMap<usize, (usize, usize, u32)> = BTreeMap::new();
        for (idx, item) in self.session_queue.iter().enumerate() {
            if let Some(st) = item.stage_index {
                let entry = stage_map.entry(st).or_insert((0, 0, item.duration));
                entry.1 += 1;
                if self.session_drawn_indices.contains(&idx) {
                    entry.0 += 1;
                }
            }
        }
        let stage_breakdown = stage_map
            .into_iter()
            .map(|(st, (done, total, dur))| (st, done, total, dur))
            .collect();
        FinishedSummary {
            completed_count: self.session_drawn_indices.len(),
            total_queued: self.session_queue.len(),
            actual_elapsed_secs,
            planned_total_secs,
            is_class_mode,
            stage_breakdown,
        }
    }

    fn close_player_window_capturing(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_player_win = self.player_window == Some(window.window_handle());
        if is_player_win {
            self.capture_and_save_player_window_state(window);
            self.player_window = None;
            self._player_bounds_sub = None;
            self.player_window_opening = false;
            window.remove_window();
            return true;
        }
        if self.player_window.is_some() {
            self.close_player_window_for_exit(cx);
        }
        false
    }

    pub fn finish_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let closed_current = self.close_player_window_capturing(window, cx);
        // Bug #6 fix: `finish()` returns only unflushed delta; `actual_elapsed_seconds()` stays accurate.
        let now = Instant::now();
        let delta = self.timer.finish(now);
        if delta > 0 {
            let today = platform::local_today_date_key();
            record_daily_seconds(&mut self.data, &today, delta);
        }
        let actual = self.timer.actual_elapsed_seconds(now);
        self.finished_summary = self.build_finished_summary(actual);
        self.clear_session_player_state();
        self.save_data_immediately();
        self.save_window_state_now();
        if closed_current && let Some(main_handle) = self.main_window {
            cx.spawn(async move |_weak, cx| {
                let _ = cx.update_window(main_handle, |_, mw, _| mw.activate_window());
            })
            .detach();
        }
        cx.notify();
    }

    pub fn stop_session_to_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.close_player_window_capturing(window, cx);
        let delta = self.timer.stop_to_setup(Instant::now());
        if delta > 0 {
            let today = platform::local_today_date_key();
            record_daily_seconds(&mut self.data, &today, delta);
        }
        self.clear_session_player_state();
        self.save_data_immediately();
        self.save_window_state_now();
        cx.notify();
    }

    pub fn next_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.timer.phase() == SessionPhase::StageBreak {
            self.continue_from_break(window, cx);
            return;
        }
        let Some(cur) = self.session_queue.get(self.current_index).cloned() else {
            return;
        };
        let today = platform::local_today_date_key();
        let now_ms = now_epoch_millis();
        let use_global = self.active_uses_global_history();
        let preset_id = self.current_preset_id.clone();
        record_practice(
            &mut self.data,
            &cur.file,
            &today,
            now_ms,
            use_global,
            preset_id.as_deref(),
        );
        self.session_drawn_indices.insert(self.current_index);
        self.schedule_data_save(cx);

        if self.data.settings.enable_stage_alert && cur.is_last_in_stage && !cur.is_last_total {
            self.next_stage_index = cur.stage_index.unwrap_or(1) + 1;
            self.timer.start_break(
                self.data.settings.break_duration.max(1),
                self.data.settings.auto_continue,
                Instant::now(),
            );
            if self.data.settings.sound_enabled {
                audio::play_stage_alert();
            }
            self.canvas.context_menu_pos = None;
            cx.notify();
            return;
        }

        if self.current_index + 1 < self.session_queue.len() {
            self.advance_to_index(self.current_index + 1, cx);
        } else {
            self.finish_session(window, cx);
        }
    }

    pub fn skip_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.timer.phase() == SessionPhase::StageBreak {
            return;
        }
        if self.current_index + 1 < self.session_queue.len() {
            self.advance_to_index(self.current_index + 1, cx);
        } else {
            self.finish_session(window, cx);
        }
    }

    pub fn prev_image(&mut self, cx: &mut Context<Self>) {
        if self.current_index == 0 {
            return;
        }
        // Bug #5 fix: `start_image` always resumes `Playing` and active practice clock even if paused!
        self.advance_to_index(self.current_index - 1, cx);
    }

    pub fn continue_from_break(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.current_index + 1 < self.session_queue.len() {
            self.advance_to_index(self.current_index + 1, cx);
        } else {
            self.finish_session(window, cx);
        }
    }

    fn advance_to_index(&mut self, index: usize, cx: &mut Context<Self>) {
        self.current_index = index;
        self.canvas.zoom = 1.0;
        self.canvas.pan = (0.0, 0.0);
        self.canvas.drag_anchor = None;
        self.canvas.context_menu_pos = None;
        self.canvas.milestone_flash = None;
        self.canvas.current_random_flip = self.data.settings.random_flip && self.rng.next_bool();
        if let Some(item) = self.session_queue.get(index) {
            self.timer.start_image(item.duration, Instant::now());
        }
        self.load_current_frame(cx);
        cx.notify();
    }

    pub fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        self.timer.toggle_pause(Instant::now());
        cx.notify();
    }

    pub fn adjust_time(&mut self, delta_secs: i32, cx: &mut Context<Self>) {
        self.timer.adjust_seconds(delta_secs, Instant::now());
        cx.notify();
    }

    pub fn toggle_grayscale(&mut self, cx: &mut Context<Self>) {
        self.data.settings.grayscale = !self.data.settings.grayscale;
        self.schedule_data_save(cx);
        if self.is_in_session() {
            self.load_current_frame(cx);
        }
        cx.notify();
    }

    pub fn toggle_flip_horizontal(&mut self, cx: &mut Context<Self>) {
        self.data.settings.flip_horizontal = !self.data.settings.flip_horizontal;
        self.schedule_data_save(cx);
        if self.is_in_session() {
            self.load_current_frame(cx);
        }
        cx.notify();
    }

    pub fn replace_current_image(&mut self, cx: &mut Context<Self>) {
        let pool = if let Some(st_1) = self
            .session_queue
            .get(self.current_index)
            .and_then(|i| i.stage_index)
            && let Some(stage) = self.data.class_stages.get(st_1.saturating_sub(1))
            && !stage.stage_files.is_empty()
        {
            stage.stage_files.clone()
        } else {
            self.data.library.clone()
        };
        if replace_with_random_other(
            &mut self.session_queue,
            self.current_index,
            &pool,
            &mut self.rng,
        ) {
            self.canvas.zoom = 1.0;
            self.canvas.pan = (0.0, 0.0);
            self.canvas.context_menu_pos = None;
            self.canvas.current_random_flip =
                self.data.settings.random_flip && self.rng.next_bool();
            self.load_current_frame(cx);
            self.show_toast("已随机替换当前图片", ToastKind::Info, cx);
        } else {
            self.show_toast("没有其他可替换的图片", ToastKind::Warning, cx);
        }
    }

    pub fn reset_canvas_transform(&mut self, cx: &mut Context<Self>) {
        self.canvas.zoom = 1.0;
        self.canvas.pan = (0.0, 0.0);
        self.canvas.drag_anchor = None;
        cx.notify();
    }

    pub fn on_pointer_near_top(&mut self, near_top: bool, cx: &mut Context<Self>) {
        if !self.is_in_session() || self.is_mini_mode {
            return;
        }
        if near_top {
            self.canvas.titlebar_hide_task = None;
            if !self.canvas.hud_titlebar_visible {
                self.canvas.hud_titlebar_visible = true;
                cx.notify();
            }
        } else if self.canvas.hud_titlebar_visible && self.canvas.titlebar_hide_task.is_none() {
            self.canvas.titlebar_hide_task = Some(cx.spawn(async move |weak, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(1000))
                    .await;
                let _ = weak.update(cx, |app, cx| {
                    app.canvas.hud_titlebar_visible = false;
                    app.canvas.titlebar_hide_task = None;
                    cx.notify();
                });
            }));
        }
    }

    fn finish_session_from_tick(&mut self, today: &str, now: Instant, cx: &mut Context<Self>) {
        let was_mini = self.is_mini_mode;
        let suppress = self.is_player_bounds_capture_suppressed();
        let player_handle = self.player_window.take();
        self._player_bounds_sub = None;
        self.player_window_opening = false;

        let delta = self.timer.finish(now);
        if delta > 0 {
            record_daily_seconds(&mut self.data, today, delta);
        }
        let actual = self.timer.actual_elapsed_seconds(now);
        self.finished_summary = self.build_finished_summary(actual);
        self.clear_session_player_state();
        self.save_data_immediately();
        self.save_window_state_now();

        let main_handle = self.main_window;
        cx.spawn(async move |weak, cx| {
            if let Some(ph) = player_handle
                && let Ok((raw, max)) = cx.update_window(ph, |_, pw, _| {
                    let raw = platform::get_window_rect_physical(pw);
                    let max = pw.is_maximized();
                    pw.remove_window();
                    (raw, max)
                })
            {
                let _ = weak.update(cx, |app, _cx| {
                    if !suppress {
                        app.record_player_rect_raw(raw, max, was_mini);
                    }
                    app.save_window_state_now();
                });
            }
            if let Some(mh) = main_handle {
                let _ = cx.update_window(mh, |_, mw, _| mw.activate_window());
            }
            let _ = weak.update(cx, |_app, cx| cx.notify());
        })
        .detach();
    }

    fn on_timer_tick(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let mut dirty = false;

        if let Some((_, _, expires)) = &self.toast
            && now >= *expires
        {
            self.toast = None;
            dirty = true;
        }

        if let Some((_, started)) = self.canvas.milestone_flash
            && now.duration_since(started) >= Duration::from_millis(700)
        {
            self.canvas.milestone_flash = None;
            dirty = true;
        }

        if !self.is_in_session() {
            if dirty {
                cx.notify();
            }
            return;
        }

        let phase_before = self.timer.phase();
        let tick = self.timer.tick(now);

        if let Some(milestone) = tick.milestone {
            self.canvas.milestone_flash = Some((milestone, now));
        }
        if let Some(sec) = tick.countdown_beep
            && self.data.settings.sound_enabled
        {
            if sec == 1 {
                audio::play_countdown_final();
            } else {
                audio::play_countdown_tick();
            }
        }
        if tick.expired {
            match phase_before {
                SessionPhase::Playing => {
                    // Auto-advance at expiry: record drawn and move on (or stage break / finish).
                    if let Some(cur) = self.session_queue.get(self.current_index).cloned() {
                        let today = platform::local_today_date_key();
                        let now_ms = now_epoch_millis();
                        let use_global = self.active_uses_global_history();
                        let preset_id = self.current_preset_id.clone();
                        record_practice(
                            &mut self.data,
                            &cur.file,
                            &today,
                            now_ms,
                            use_global,
                            preset_id.as_deref(),
                        );
                        self.session_drawn_indices.insert(self.current_index);
                        self.schedule_data_save(cx);

                        if self.data.settings.enable_stage_alert
                            && cur.is_last_in_stage
                            && !cur.is_last_total
                        {
                            self.next_stage_index = cur.stage_index.unwrap_or(1) + 1;
                            self.timer.start_break(
                                self.data.settings.break_duration.max(1),
                                self.data.settings.auto_continue,
                                now,
                            );
                            if self.data.settings.sound_enabled {
                                audio::play_stage_alert();
                            }
                        } else if self.current_index + 1 < self.session_queue.len() {
                            self.advance_to_index(self.current_index + 1, cx);
                        } else {
                            self.finish_session_from_tick(&today, now, cx);
                        }
                    }
                }
                SessionPhase::StageBreak => {
                    if self.current_index + 1 < self.session_queue.len() {
                        self.advance_to_index(self.current_index + 1, cx);
                    } else {
                        let today = platform::local_today_date_key();
                        self.finish_session_from_tick(&today, now, cx);
                    }
                }
                _ => {}
            }
            cx.notify();
            return;
        }

        if dirty
            || phase_before == SessionPhase::Playing
            || phase_before == SessionPhase::StageBreak
        {
            cx.notify();
        }
    }

    // -------------------------------------------------------------------------
    // Mini Floating Mode
    // -------------------------------------------------------------------------

    pub fn toggle_mini_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_mini_mode {
            self.exit_mini_mode(window, cx);
        } else {
            self.enter_mini_mode(window, cx);
        }
    }

    pub fn enter_mini_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_mini_mode {
            return;
        }
        let Some(player_handle) = self.player_window else {
            return;
        };
        let is_player_win = window.window_handle() == player_handle;
        let cur_player_rect = if is_player_win {
            let is_max = window.is_maximized();
            platform::get_window_rect_physical(window)
                .filter(|&raw| Self::is_valid_physical_rect(PhysicalRect::from_tuple(raw)))
                .map(|raw| (raw, is_max))
        } else {
            cx.update_window(player_handle, |_, pw, _| {
                let is_max = pw.is_maximized();
                platform::get_window_rect_physical(pw)
                    .filter(|&raw| Self::is_valid_physical_rect(PhysicalRect::from_tuple(raw)))
                    .map(|raw| (raw, is_max))
            })
            .ok()
            .flatten()
        };
        if let Some((raw, is_max)) = cur_player_rect
            && !is_max
        {
            self.window_state.player_rect = Some(PhysicalRect::from_tuple(raw));
        }
        self.save_window_state_now();

        self.saved_normal_rect = cur_player_rect
            .map(|(raw, _)| raw)
            .or_else(|| self.window_state.player_rect.map(PhysicalRect::to_tuple));
        self.saved_normal_topmost = self.player_is_always_on_top;
        self.is_mini_mode = true;
        self.canvas.context_menu_pos = None;
        self.player_is_always_on_top = true;
        if is_player_win {
            platform::set_window_always_on_top(window, true);
        } else {
            let _ = cx.update_window(player_handle, |_, pw, _| {
                platform::set_window_always_on_top(pw, true);
            });
        }
        let target_rect = self.window_state.mini_rect.or_else(|| {
            platform::work_area_bottom_right_physical(
                MINI_WINDOW_WIDTH,
                MINI_WINDOW_HEIGHT,
                MINI_WINDOW_MARGIN,
            )
            .map(|(x, y)| PhysicalRect {
                x,
                y,
                width: MINI_WINDOW_WIDTH,
                height: MINI_WINDOW_HEIGHT,
            })
        });
        if let Some(rect) = target_rect {
            self.schedule_apply_physical_rect(player_handle, rect, true, cx);
        }
        cx.notify();
    }

    pub fn exit_mini_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_mini_mode {
            return;
        }
        let Some(player_handle) = self.player_window else {
            self.is_mini_mode = false;
            return;
        };
        let is_player_win = window.window_handle() == player_handle;
        if is_player_win {
            self.capture_and_save_player_window_state(window);
        } else if let Ok((raw, max)) = cx.update_window(player_handle, |_, pw, _| {
            let raw = platform::get_window_rect_physical(pw);
            let max = pw.is_maximized();
            (raw, max)
        }) {
            if !self.is_player_bounds_capture_suppressed() {
                self.record_player_rect_raw(raw, max, true);
            }
            self.save_window_state_now();
        }
        self.is_mini_mode = false;
        let restore_topmost = self.saved_normal_topmost;
        self.player_is_always_on_top = restore_topmost;
        if is_player_win {
            platform::set_window_always_on_top(window, restore_topmost);
        } else {
            let _ = cx.update_window(player_handle, |_, pw, _| {
                platform::set_window_always_on_top(pw, restore_topmost);
            });
        }
        let fallback_rect = self.saved_normal_rect.take().map(PhysicalRect::from_tuple);
        let target_rect = self.window_state.player_rect.or(fallback_rect);
        if let Some(rect) = target_rect {
            self.schedule_apply_physical_rect(player_handle, rect, true, cx);
        }
        cx.notify();
    }

    // -------------------------------------------------------------------------
    // Presets & Unsaved Guard
    // -------------------------------------------------------------------------

    fn stash_default_workspace_if_needed(&mut self) {
        if self.current_preset_id.is_none() {
            self.default_library_backup = Some(self.data.library.clone());
            self.default_settings_backup = Some(self.data.settings.clone());
            self.default_stages_backup = Some(self.data.class_stages.clone());
        }
    }

    pub fn create_preset(&mut self, name: String, use_local_history: bool, cx: &mut Context<Self>) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            self.show_toast("请输入预设名称", ToastKind::Warning, cx);
            return;
        }
        // Save current default workspace before switching to the new preset.
        self.stash_default_workspace_if_needed();
        let id = format!("{}", now_epoch_millis());
        let local_history = if use_local_history {
            BTreeSet::new()
        } else {
            self.data.drawn_history.clone()
        };
        let preset = Preset {
            id: id.clone(),
            name: trimmed.to_string(),
            settings: self.data.settings.clone(),
            class_stages: self.data.class_stages.clone(),
            use_global_history: !use_local_history,
            local_history,
            saved_paths: self.data.library.clone(),
        };
        self.data.presets.push(preset);
        // Bug #7 fix: immediately activate the newly created preset & snapshot!
        self.current_preset_id = Some(id);
        self.last_saved_snapshot = Some(self.current_snapshot());
        self.preset_ui.name_draft.clear();
        self.save_data_immediately();
        self.show_toast(
            format!("已创建并切换预设「{trimmed}」"),
            ToastKind::Success,
            cx,
        );
    }

    pub fn save_current_preset(&mut self, cx: &mut Context<Self>) {
        let Some(active_id) = self.current_preset_id.clone() else {
            return;
        };
        if let Some(pos) = self.data.presets.iter().position(|p| p.id == active_id) {
            self.data.presets[pos].settings = self.data.settings.clone();
            self.data.presets[pos].class_stages = self.data.class_stages.clone();
            self.data.presets[pos].saved_paths = self.data.library.clone();
            self.last_saved_snapshot = Some(self.current_snapshot());
            self.save_data_immediately();
            let name = self.data.presets[pos].name.clone();
            self.show_toast(format!("已保存预设「{name}」"), ToastKind::Success, cx);
        }
    }

    pub fn request_load_preset(&mut self, preset_id: String, cx: &mut Context<Self>) {
        if self.current_preset_id.as_deref() == Some(preset_id.as_str()) {
            return;
        }
        if self.is_current_preset_dirty() {
            self.pending_action = Some(PendingAction::SwitchPreset(preset_id));
            self.active_modal = Some(ActiveModal::UnsavedConfirm);
            cx.notify();
            return;
        }
        self.apply_load_preset(&preset_id, cx);
    }

    pub fn apply_load_preset(&mut self, preset_id: &str, cx: &mut Context<Self>) {
        let Some(preset) = self
            .data
            .presets
            .iter()
            .find(|p| p.id == preset_id)
            .cloned()
        else {
            return;
        };
        self.stash_default_workspace_if_needed();
        self.data.settings = preset.settings.clone();
        self.data.class_stages = if preset.class_stages.is_empty() {
            default_class_stages()
        } else {
            preset.class_stages.clone()
        };
        self.data.library = preset.saved_paths.clone();
        self.current_preset_id = Some(preset.id.clone());
        self.last_saved_snapshot = Some(self.current_snapshot());
        self.run_missing_check(cx);
        self.show_toast(
            format!("已加载预设「{}」", preset.name),
            ToastKind::Success,
            cx,
        );
    }

    pub fn request_exit_preset(&mut self, cx: &mut Context<Self>) {
        if self.current_preset_id.is_none() {
            return;
        }
        if self.is_current_preset_dirty() {
            self.pending_action = Some(PendingAction::ExitPreset);
            self.active_modal = Some(ActiveModal::UnsavedConfirm);
            cx.notify();
            return;
        }
        self.apply_exit_preset(cx);
    }

    pub fn apply_exit_preset(&mut self, cx: &mut Context<Self>) {
        if let Some(lib) = self.default_library_backup.take() {
            self.data.library = lib;
        }
        if let Some(s) = self.default_settings_backup.take() {
            self.data.settings = s;
        }
        if let Some(st) = self.default_stages_backup.take() {
            self.data.class_stages = st;
        }
        self.current_preset_id = None;
        self.last_saved_snapshot = None;
        self.run_missing_check(cx);
        self.show_toast("已退出预设，回到默认素材库", ToastKind::Info, cx);
    }

    pub fn delete_preset(&mut self, preset_id: &str, cx: &mut Context<Self>) {
        self.data.presets.retain(|p| p.id != preset_id);
        self.preset_ui.confirm_delete_id = None;
        if self.current_preset_id.as_deref() == Some(preset_id) {
            self.apply_exit_preset(cx);
        }
        self.save_data_immediately();
        self.show_toast("已删除预设", ToastKind::Info, cx);
    }

    pub fn request_reset_defaults(&mut self, cx: &mut Context<Self>) {
        if self.is_current_preset_dirty() {
            self.pending_action = Some(PendingAction::ResetDefaults);
            self.active_modal = Some(ActiveModal::UnsavedConfirm);
            cx.notify();
            return;
        }
        self.apply_reset_defaults(cx);
    }

    pub fn apply_reset_defaults(&mut self, cx: &mut Context<Self>) {
        self.data.settings = Settings::default();
        self.data.class_stages = default_class_stages();
        self.schedule_data_save(cx);
        self.show_toast("已恢复默认设置", ToastKind::Info, cx);
    }

    pub fn resolve_unsaved(
        &mut self,
        save_first: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if save_first {
            self.save_current_preset(cx);
        }
        let Some(action) = self.pending_action.take() else {
            self.active_modal = None;
            cx.notify();
            return;
        };
        self.active_modal = None;
        match action {
            PendingAction::SwitchPreset(id) => self.apply_load_preset(&id, cx),
            PendingAction::ExitPreset => self.apply_exit_preset(cx),
            PendingAction::CreatePreset => {}
            PendingAction::ResetDefaults => self.apply_reset_defaults(cx),
            PendingAction::CloseWindow => {
                self.flush_active_practice_seconds();
                self.save_data_immediately();
                self.capture_and_save_window_state(window);
                self.close_player_window_for_exit(cx);
                window.remove_window();
            }
        }
        cx.notify();
    }

    pub fn cancel_unsaved(&mut self, cx: &mut Context<Self>) {
        self.pending_action = None;
        self.active_modal = None;
        cx.notify();
    }

    // -------------------------------------------------------------------------
    // Stats editing helpers
    // -------------------------------------------------------------------------

    pub fn set_item_rating(&mut self, id: &str, rating: u8, cx: &mut Context<Self>) {
        update_practice_rating(&mut self.data, id, rating);
        self.schedule_data_save(cx);
        cx.notify();
    }

    pub fn set_item_note(&mut self, id: &str, note: String, cx: &mut Context<Self>) {
        update_practice_note(&mut self.data, id, note);
        self.stats_ui.editing_note_id = None;
        self.stats_ui.note_draft.clear();
        self.schedule_data_save(cx);
        cx.notify();
    }

    // -------------------------------------------------------------------------
    // Queue Preview mutations
    // -------------------------------------------------------------------------

    pub fn queue_move_within_stage(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if let Some(q) = &mut self.pending_session_queue
            && move_queue_item_within_stage(q, from, to)
        {
            cx.notify();
        }
    }

    pub fn queue_remove(&mut self, idx: usize, cx: &mut Context<Self>) {
        if let Some(q) = &mut self.pending_session_queue {
            let _ = remove_queue_item(q, idx);
            cx.notify();
        }
    }

    pub fn queue_add_from_library(&mut self, item: LibraryItem, cx: &mut Context<Self>) {
        let dur = self.data.settings.duration;
        if let Some(q) = &mut self.pending_session_queue {
            let stage_index = if self.data.settings.is_class_mode {
                q.last().and_then(|i| i.stage_index).or(Some(1))
            } else {
                None
            };
            let idx = q.len();
            insert_queue_item(
                q,
                idx,
                SessionItem {
                    file: item,
                    duration: dur,
                    stage_index,
                    is_last_in_stage: false,
                    is_last_total: false,
                },
            );
            cx.notify();
        }
    }

    pub fn queue_autocomplete(&mut self, cx: &mut Context<Self>) {
        let target = if self.data.settings.count > 0 {
            self.data.settings.count as usize
        } else {
            self.data.library.len()
        };
        let hist = self.active_history_cloned();
        let pool = self.data.library.clone();
        let settings = self.data.settings.clone();
        if let Some(q) = &mut self.pending_session_queue
            && q.len() < target
            && !pool.is_empty()
        {
            let needed = target - q.len();
            let extras = build_sequence(&pool, needed, &settings, &hist, &mut self.rng);
            for file in extras {
                let idx = q.len();
                insert_queue_item(
                    q,
                    idx,
                    SessionItem {
                        file,
                        duration: settings.duration,
                        stage_index: None,
                        is_last_in_stage: false,
                        is_last_total: false,
                    },
                );
            }
            cx.notify();
        }
    }

    pub fn queue_strip_drawn(&mut self, cx: &mut Context<Self>) {
        let hist = self.active_history_cloned();
        if let Some(q) = &mut self.pending_session_queue {
            let removed = remove_drawn_from_queue(q, &hist);
            self.show_toast(
                format!("已从队列移除 {removed} 张已画图片"),
                ToastKind::Info,
                cx,
            );
        }
    }

    // -------------------------------------------------------------------------
    // Lightweight Text Input & Global Keyboard Shortcuts
    // -------------------------------------------------------------------------

    pub fn begin_text_input(
        &mut self,
        target: TextInputTarget,
        initial: String,
        cx: &mut Context<Self>,
    ) {
        self.text_focus = Some(target);
        self.text_draft = initial;
        cx.notify();
    }

    pub fn commit_text_input(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.text_focus.take() else {
            return;
        };
        let val = std::mem::take(&mut self.text_draft);
        match target {
            TextInputTarget::PresetName => {
                self.preset_ui.name_draft = val;
            }
            TextInputTarget::StatsNote(id) => {
                self.set_item_note(&id, val, cx);
                return;
            }
            TextInputTarget::DurationSecs => {
                if let Ok(n) = val.trim().parse::<u32>() {
                    self.data.settings.duration = n.max(1);
                    self.schedule_data_save(cx);
                }
            }
            TextInputTarget::FixedCount => {
                if let Ok(n) = val.trim().parse::<u32>() {
                    self.data.settings.count = n.min(999);
                    self.schedule_data_save(cx);
                }
            }
            TextInputTarget::BreakSecs => {
                if let Ok(n) = val.trim().parse::<u32>() {
                    self.data.settings.break_duration = n.clamp(1, 60);
                    self.schedule_data_save(cx);
                }
            }
            TextInputTarget::StageDuration(idx) => {
                if let Ok(n) = val.trim().parse::<u32>()
                    && let Some(st) = self.data.class_stages.get_mut(idx)
                {
                    st.duration = n.max(1);
                    self.schedule_data_save(cx);
                }
            }
            TextInputTarget::StageCount(idx) => {
                if let Ok(n) = val.trim().parse::<u32>()
                    && let Some(st) = self.data.class_stages.get_mut(idx)
                {
                    st.count = n.max(1);
                    self.schedule_data_save(cx);
                }
            }
        }
        cx.notify();
    }

    pub fn handle_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;

        // If typing in a text field, route edits there first.
        if let Some(target) = self.text_focus.clone() {
            match key {
                "escape" => {
                    self.text_focus = None;
                    self.text_draft.clear();
                    cx.notify();
                }
                "enter" => {
                    if matches!(target, TextInputTarget::PresetName) {
                        let name = std::mem::take(&mut self.text_draft);
                        let local = self.preset_ui.use_local_history;
                        self.text_focus = None;
                        self.create_preset(name, local, cx);
                    } else {
                        self.commit_text_input(cx);
                    }
                }
                "backspace" => {
                    self.text_draft.pop();
                    if matches!(target, TextInputTarget::PresetName) {
                        self.preset_ui.name_draft = self.text_draft.clone();
                    }
                    cx.notify();
                }
                "v" if mods.control => {
                    if let Some(item) = cx.read_from_clipboard()
                        && let Some(text) = item.text()
                    {
                        self.text_draft.push_str(&text);
                        if matches!(target, TextInputTarget::PresetName) {
                            self.preset_ui.name_draft = self.text_draft.clone();
                        }
                        cx.notify();
                    }
                }
                _ => {
                    if !mods.control && !mods.alt {
                        if let Some(ch) = &event.keystroke.key_char {
                            self.text_draft.push_str(ch);
                        } else if key.chars().count() == 1 {
                            self.text_draft.push_str(key);
                        }
                        if matches!(target, TextInputTarget::PresetName) {
                            self.preset_ui.name_draft = self.text_draft.clone();
                        }
                        cx.notify();
                    }
                }
            }
            return;
        }

        // Escape always closes active modal / context menu / lightbox.
        if key == "escape" {
            if self.canvas.context_menu_pos.is_some() {
                self.canvas.context_menu_pos = None;
                cx.notify();
                return;
            }
            if self.active_modal.is_some() {
                self.close_modal(cx);
                return;
            }
        }

        // Do not fire session shortcuts while a modal is open.
        if self.active_modal.is_some() {
            return;
        }

        match self.timer.phase() {
            SessionPhase::StageBreak => match key {
                "space" | "enter" | "right" => self.continue_from_break(window, cx),
                _ => {}
            },
            SessionPhase::Playing | SessionPhase::Paused => match key {
                "space" => self.toggle_pause(cx),
                "right" => self.next_image(window, cx),
                "left" => self.prev_image(cx),
                "s" => self.skip_image(window, cx),
                "g" => self.toggle_grayscale(cx),
                "h" => self.toggle_flip_horizontal(cx),
                "m" => self.toggle_mini_mode(window, cx),
                "r" => self.reset_canvas_transform(cx),
                "[" => self.adjust_time(-15, cx),
                "]" => self.adjust_time(15, cx),
                _ => {}
            },
            _ => {}
        }
    }

    pub fn set_duration_secs(&mut self, secs: u32, cx: &mut Context<Self>) {
        self.data.settings.duration = secs.max(1);
        self.schedule_data_save(cx);
        cx.notify();
    }

    pub fn set_fixed_count(&mut self, count: u32, cx: &mut Context<Self>) {
        self.data.settings.count = count.min(999);
        self.schedule_data_save(cx);
        cx.notify();
    }

    pub fn set_fit_mode(&mut self, mode: FitMode, cx: &mut Context<Self>) {
        self.data.settings.fit_mode = mode;
        self.schedule_data_save(cx);
        cx.notify();
    }

    pub fn set_playback_order(&mut self, order: PlaybackOrder, cx: &mut Context<Self>) {
        self.data.settings.playback_order = order;
        self.schedule_data_save(cx);
        cx.notify();
    }

    pub fn add_class_stage(&mut self, cx: &mut Context<Self>) {
        self.data.class_stages.push(ClassStage {
            duration: DEFAULT_DURATION_SECS,
            count: 5,
            stage_files: Vec::new(),
            folder_name: None,
        });
        self.schedule_data_save(cx);
        cx.notify();
    }

    pub fn remove_class_stage(&mut self, idx: usize, cx: &mut Context<Self>) {
        if self.data.class_stages.len() <= 1 || idx >= self.data.class_stages.len() {
            return;
        }
        self.data.class_stages.remove(idx);
        self.schedule_data_save(cx);
        cx.notify();
    }

    pub fn toggle_stage_break_alert(&mut self, cx: &mut Context<Self>) {
        self.data.settings.enable_stage_alert = !self.data.settings.enable_stage_alert;
        self.schedule_data_save(cx);
        cx.notify();
    }

    pub fn toggle_stage_auto_continue(&mut self, cx: &mut Context<Self>) {
        self.data.settings.auto_continue = !self.data.settings.auto_continue;
        self.schedule_data_save(cx);
        cx.notify();
    }

    pub fn set_break_duration(&mut self, secs: u32, cx: &mut Context<Self>) {
        self.data.settings.break_duration = secs.clamp(1, 60);
        if self.data.settings.break_duration == 0 {
            self.data.settings.break_duration = DEFAULT_BREAK_DURATION_SECS;
        }
        self.schedule_data_save(cx);
        cx.notify();
    }

    /// Helper: returns sorted list of distinct folder names present in a slice of items.
    #[must_use]
    pub fn collect_folders(items: &[LibraryItem]) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for item in items {
            *counts.entry(item.group_name.clone()).or_insert(0) += 1;
        }
        counts.into_iter().collect()
    }
}
