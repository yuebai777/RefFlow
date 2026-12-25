#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app_state;
mod audio;
mod media;
mod platform;
mod ui;

use gpui::{
    App, Bounds, Context, IntoElement, ParentElement, QuitMode, Render, Styled, TitlebarOptions,
    Window, WindowBounds, WindowOptions, div, prelude::*, px, size,
};
use gpui_platform::application;
use refflow_core::SessionPhase;
use refflow_core::window_state::{
    DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH, WindowState, default_window_state_path,
    load_window_state,
};

use crate::app_state::{ActiveModal, RefFlowApp};
use crate::ui::titlebar::{TitleBarActions, render_titlebar};
use crate::ui::{finished, mini_player, modals, player, setup, theme, widgets};

const APP_WINDOW_TITLE: &str = "RefFlow";
const MAIN_MIN_WIDTH: f32 = 720.0;
const MAIN_MIN_HEIGHT: f32 = 500.0;

impl Render for RefFlowApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_theme_for_window(window);
        let is_player_win = self.player_window == Some(window.window_handle())
            || (self.main_window.is_some() && self.main_window != Some(window.window_handle()));
        let toast = self.toast.clone();

        if is_player_win {
            let in_session = self.is_in_session();
            let mini_mode = self.is_mini_mode;
            let player_titlebar_actions = TitleBarActions {
                on_toggle_pin: Self::toggle_player_pin,
                on_request_close: Self::request_close_player_window,
            };

            let mut root = div()
                .id("refflow-player-root")
                .track_focus(&self.player_focus_handle)
                .on_key_down(cx.listener(Self::handle_key_down))
                .size_full()
                .relative()
                .flex()
                .flex_col()
                .bg(theme::bg_canvas())
                .text_color(theme::text_primary());

            if mini_mode {
                root = root.child(
                    div()
                        .flex_1()
                        .min_h(px(0.0))
                        .w_full()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .child(mini_player::render_mini_player(self, window, cx)),
                );
            } else if in_session {
                // Dedicated Practice Window with auto-hiding overlay titlebar (top 60px trigger, 1s hide delay).
                root = root.child(
                    div()
                        .flex_1()
                        .min_h(px(0.0))
                        .w_full()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .child(player::render_player(self, window, cx)),
                );
                if self.canvas.hud_titlebar_visible {
                    root = root.child(div().absolute().top_0().left_0().right_0().child(
                        render_titlebar(
                            self.player_is_always_on_top,
                            self.player_is_maximized,
                            player_titlebar_actions,
                            cx,
                        ),
                    ));
                }
            }

            // Lightbox overlay when opened from inside the Practice Window.
            if matches!(self.active_modal, Some(ActiveModal::Lightbox)) && self.lightbox_in_player {
                root = root.child(modals::lightbox::render_lightbox(self, window, cx));
            }

            if let Some((msg, kind, _)) = toast {
                root = root.child(
                    div()
                        .absolute()
                        .bottom(px(20.0))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(widgets::toast_banner(msg, kind)),
                );
            }

            return root;
        }

        // Main Setup / Finished Window.
        let phase = self.phase();
        let titlebar_actions = TitleBarActions {
            on_toggle_pin: Self::toggle_pin,
            on_request_close: Self::request_close_window,
        };

        let mut root = div()
            .id("refflow-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(theme::bg_app())
            .text_color(theme::text_primary());

        // Persistent 40px titlebar in Setup and Finished screens.
        root = root.child(render_titlebar(
            self.is_always_on_top,
            self.is_maximized,
            titlebar_actions,
            cx,
        ));
        let body = match phase {
            SessionPhase::Finished => {
                finished::render_finished(self, window, cx).into_any_element()
            }
            _ => setup::render_setup(self, window, cx).into_any_element(),
        };
        root = root.child(
            div()
                .flex_1()
                .min_h(px(0.0))
                .w_full()
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(body),
        );

        // Active modal overlay (Lightbox belongs to Practice Window when `lightbox_in_player` is set).
        if let Some(active) = self.active_modal.clone()
            && !(matches!(active, ActiveModal::Lightbox) && self.lightbox_in_player)
        {
            let modal_el = match active {
                ActiveModal::LibraryManager => {
                    modals::library_modal::render_library_modal(self, window, cx).into_any_element()
                }
                ActiveModal::MissingManager => {
                    modals::missing_modal::render_missing_modal(self, window, cx).into_any_element()
                }
                ActiveModal::HistoryManager => {
                    modals::history_modal::render_history_modal(self, window, cx).into_any_element()
                }
                ActiveModal::Lightbox => {
                    modals::lightbox::render_lightbox(self, window, cx).into_any_element()
                }
                ActiveModal::ClassEditor => {
                    modals::class_editor::render_class_editor(self, window, cx).into_any_element()
                }
                ActiveModal::StageFiles(idx) => {
                    modals::stage_files::render_stage_files_modal(self, idx, window, cx)
                        .into_any_element()
                }
                ActiveModal::StagePicker(idx) => {
                    modals::stage_files::render_stage_picker_modal(self, idx, window, cx)
                        .into_any_element()
                }
                ActiveModal::QueuePreview => {
                    modals::queue_preview::render_queue_preview_modal(self, window, cx)
                        .into_any_element()
                }
                ActiveModal::ConflictConfirm => {
                    modals::conflict_modal::render_conflict_modal(self, window, cx)
                        .into_any_element()
                }
                ActiveModal::PresetManager => {
                    modals::preset_modal::render_preset_modal(self, window, cx).into_any_element()
                }
                ActiveModal::UnsavedConfirm => {
                    modals::unsaved_modal::render_unsaved_modal(self, window, cx).into_any_element()
                }
                ActiveModal::StatsManager => {
                    modals::stats_modal::render_stats_modal(self, window, cx).into_any_element()
                }
            };
            root = root.child(modal_el);
        }

        // Transient floating toast banner (bottom-center).
        if let Some((msg, kind, _)) = toast {
            let toast_el = widgets::toast_banner(msg, kind);
            root = root.child(
                div()
                    .absolute()
                    .bottom(px(20.0))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(toast_el),
            );
        }

        root
    }
}

fn build_initial_window_bounds(state: &WindowState, cx: &App) -> WindowBounds {
    let window_size = size(px(DEFAULT_WINDOW_WIDTH), px(DEFAULT_WINDOW_HEIGHT));
    let bounds = Bounds::centered(None, window_size, cx);

    if state.is_maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

fn main() {
    let _instance_guard = match platform::acquire_single_instance(APP_WINDOW_TITLE) {
        Some(guard) => guard,
        None => return,
    };

    let state_path = default_window_state_path();
    let initial_state = load_window_state(&state_path);

    application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            let window_bounds = build_initial_window_bounds(&initial_state, cx);
            let options = WindowOptions {
                window_bounds: Some(window_bounds),
                titlebar: Some(TitlebarOptions {
                    title: Some(APP_WINDOW_TITLE.into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                is_resizable: true,
                is_minimizable: true,
                window_min_size: Some(size(px(MAIN_MIN_WIDTH), px(MAIN_MIN_HEIGHT))),
                app_id: Some("com.yuebai.refflow".into()),
                ..Default::default()
            };

            let state_path = state_path.clone();
            let initial_state = initial_state.clone();
            let open_task = cx.open_window(options, move |window, cx| {
                cx.new(|cx| RefFlowApp::new(state_path, initial_state, window, cx))
            });
            cx.spawn(async move |cx| {
                if let Err(err) = open_task.await {
                    eprintln!("Failed to open RefFlow window: {err:#}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();

            cx.activate(true);
        });
}
