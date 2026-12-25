use std::time::Instant;

use gpui::prelude::FluentBuilder;
use gpui::{
    Context, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, ObjectFit, ParentElement, ScrollEvent, StatefulInteractiveElement, Styled,
    StyledImage, Window, WindowControlArea, div, img, px,
};
use refflow_core::{FitMode, SessionPhase, TimerUrgency, format_mm_ss};

use crate::app_state::RefFlowApp;
use crate::ui::theme;
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

const MINI_TOPBAR_HEIGHT: f32 = 28.0;
const MINI_BOTTOM_TRIGGER_HEIGHT: f32 = 56.0;
const MINI_BOTTOM_HIDE_HEIGHT: f32 = 72.0;
const MINI_ZOOM_MIN: f32 = 0.2;
const MINI_ZOOM_MAX: f32 = 12.0;
const MINI_ZOOM_STEP: f32 = 1.12;
const SCROLL_LINE_HEIGHT: f32 = 20.0;
const MONO_FONT: &str = "Consolas";

/// Renders the compact `440×330` always-on-top Mini Floating Mode window.
///
/// Honors `app.data.settings.fit_mode` (`Contain` vs `Cover`), fixing legacy Bug #11
/// where Electron's mini mode hardcoded `object-contain`.
pub fn render_mini_player(
    app: &mut RefFlowApp,
    window: &mut Window,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let viewport = window.viewport_size();
    let vw = viewport.width.as_f32().max(1.0);
    let vh = viewport.height.as_f32().max(1.0);
    let canvas_h = (vh - MINI_TOPBAR_HEIGHT).max(1.0);

    let now = Instant::now();
    let phase = app.phase();
    let remaining_secs = app.timer.remaining_secs(now);
    let urgency = app.timer.urgency(now);
    let is_paused = phase == SessionPhase::Paused;

    let total = app.session_queue.len();
    let current = if total == 0 {
        0
    } else {
        (app.current_index + 1).min(total)
    };

    let countdown_text = format_mm_ss(remaining_secs);
    let countdown_color = match urgency {
        TimerUrgency::Normal => theme::text_primary(),
        TimerUrgency::Warning => theme::accent_yellow(),
        TimerUrgency::Urgent => theme::accent_orange(),
        TimerUrgency::Critical => theme::danger_red(),
    };

    let top_bar = render_top_bar(
        countdown_text,
        countdown_color,
        is_paused,
        current,
        total,
        cx,
    );
    let canvas = render_canvas(app, phase, remaining_secs, vw, canvas_h, cx);

    div()
        .id("mini-player-root")
        .w_full()
        .h_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(theme::bg_canvas())
        .child(top_bar)
        .child(canvas)
}

fn render_top_bar(
    countdown_text: String,
    countdown_color: gpui::Hsla,
    is_paused: bool,
    current: usize,
    total: usize,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement + use<> {
    div()
        .id("mini-top-bar")
        .w_full()
        .h(px(MINI_TOPBAR_HEIGHT))
        .flex()
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .bg(theme::bg_titlebar())
        .border_b_1()
        .border_color(theme::border_titlebar())
        .child(
            div()
                .id("mini-drag-region")
                .flex_1()
                .h_full()
                .min_w(px(0.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .px(theme::SPACE_2)
                .overflow_hidden()
                .window_control_area(WindowControlArea::Drag)
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(countdown_color)
                        .whitespace_nowrap()
                        .flex_shrink_0()
                        .child(countdown_text),
                )
                .when(is_paused, |el| {
                    el.child(
                        div()
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded(theme::RADIUS_PILL)
                            .bg(theme::accent_amber())
                            .flex_shrink_0(),
                    )
                })
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::text_secondary())
                        .whitespace_nowrap()
                        .flex_shrink_0()
                        .child(format!("{current}/{total}")),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .pr(px(4.0))
                .flex_shrink_0()
                .child(
                    widgets::button(
                        "mini-expand-btn",
                        "展开",
                        ButtonVariant::Ghost,
                        ButtonSize::Xs,
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|app, _event, window, cx| {
                            app.exit_mini_mode(window, cx);
                        }),
                    ),
                )
                .child(
                    div()
                        .id("mini-close-btn")
                        .w(px(24.0))
                        .h(px(22.0))
                        .rounded(theme::RADIUS_SM)
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .cursor_pointer()
                        .text_sm()
                        .text_color(theme::text_secondary())
                        .hover(|h| h.bg(theme::danger_red()).text_color(theme::text_primary()))
                        .active(|a| a.opacity(0.85))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|app, _event, window, cx| {
                                app.stop_session_to_setup(window, cx);
                            }),
                        )
                        .child("×"),
                ),
        )
}

fn render_canvas(
    app: &mut RefFlowApp,
    phase: SessionPhase,
    remaining_secs: u32,
    canvas_w: f32,
    canvas_h: f32,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement + use<> {
    let is_break = phase == SessionPhase::StageBreak;
    let is_paused = phase == SessionPhase::Paused;
    let bottom_hovered = app.canvas.hud_bottom_hovered;
    let grayscale_active = app.data.settings.grayscale;
    let flip_active = app.data.settings.flip_horizontal;
    let zoom = if app.canvas.zoom.is_finite() {
        app.canvas.zoom.clamp(MINI_ZOOM_MIN, MINI_ZOOM_MAX)
    } else {
        1.0
    };
    let (pan_x, pan_y) = app.canvas.pan;
    let is_dragging = app.canvas.drag_anchor.is_some();

    // Bug #11 fix: respect user's `fit_mode` setting instead of hardcoding `Contain`.
    let fit_mode = app.data.settings.fit_mode;

    let current_image = app.current_frame_image();
    let has_image = current_image.is_some();
    let frame_error = app.canvas.frame_error.clone();
    let frame_loading = app.canvas.frame_loading;
    let show_zoom_badge = !is_break
        && has_image
        && ((zoom - 1.0).abs() > 0.01 || pan_x.abs() > 1.0 || pan_y.abs() > 1.0);
    let completed_stage = app.next_stage_index.saturating_sub(1).max(1);
    let break_hint = if app.data.settings.auto_continue && !app.timer.is_infinite() {
        format!("{} 后自动继续", format_mm_ss(remaining_secs))
    } else {
        "准备就绪后点击继续".to_string()
    };

    let content = if let Some(image) = current_image {
        let natural = image.size(0);
        let nat_w = natural.width.0.max(1) as f32;
        let nat_h = natural.height.0.max(1) as f32;
        let base_scale = match fit_mode {
            FitMode::Contain => (canvas_w / nat_w).min(canvas_h / nat_h),
            FitMode::Cover => (canvas_w / nat_w).max(canvas_h / nat_h),
        };
        let draw_w = (nat_w * base_scale * zoom).max(1.0);
        let draw_h = (nat_h * base_scale * zoom).max(1.0);
        let img_left = (canvas_w - draw_w) * 0.5 + pan_x;
        let img_top = (canvas_h - draw_h) * 0.5 + pan_y;

        div()
            .absolute()
            .left(px(img_left))
            .top(px(img_top))
            .w(px(draw_w))
            .h(px(draw_h))
            .child(
                img(image)
                    .w(px(draw_w))
                    .h(px(draw_h))
                    .object_fit(ObjectFit::Fill),
            )
            .into_any_element()
    } else if let Some(err) = frame_error {
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(theme::SPACE_1)
            .px(theme::SPACE_4)
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::accent_amber())
                    .child("无法加载图片"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme::text_muted())
                    .text_center()
                    .child(err),
            )
            .into_any_element()
    } else if frame_loading {
        div()
            .text_xs()
            .text_color(theme::text_muted())
            .child("加载中...")
            .into_any_element()
    } else {
        div()
            .text_xs()
            .text_color(theme::text_muted())
            .child("暂无图片")
            .into_any_element()
    };

    div()
        .id("mini-canvas")
        .relative()
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .overflow_hidden()
        .bg(theme::bg_canvas())
        .flex()
        .items_center()
        .justify_center()
        .when(!is_break && has_image && is_dragging, |el| {
            el.cursor_grabbing()
        })
        .when(!is_break && has_image && !is_dragging, |el| {
            el.cursor_grab()
        })
        .on_scroll(cx.listener(|app, event: &ScrollEvent, _window, cx| {
            if app.phase() == SessionPhase::StageBreak {
                return;
            }
            let dy = event.delta.pixel_delta(px(SCROLL_LINE_HEIGHT)).y.as_f32();
            if !dy.is_finite() || dy.abs() <= f32::EPSILON {
                return;
            }
            let base_zoom = if app.canvas.zoom.is_finite() {
                app.canvas.zoom
            } else {
                1.0
            };
            let factor = if dy > 0.0 {
                MINI_ZOOM_STEP
            } else {
                1.0 / MINI_ZOOM_STEP
            };
            let next_zoom = (base_zoom * factor).clamp(MINI_ZOOM_MIN, MINI_ZOOM_MAX);
            app.canvas.zoom = next_zoom;
            cx.notify();
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|app, event: &MouseDownEvent, _window, cx| {
                if app.phase() == SessionPhase::StageBreak {
                    return;
                }
                if event.click_count >= 2 {
                    app.reset_canvas_transform(cx);
                    return;
                }
                if app.current_frame_image().is_some() {
                    app.canvas.drag_anchor = Some((
                        event.position.x.as_f32(),
                        event.position.y.as_f32(),
                        app.canvas.pan.0,
                        app.canvas.pan.1,
                    ));
                    cx.notify();
                }
            }),
        )
        .on_hover(cx.listener(|app, hovered: &bool, _window, cx| {
            if !*hovered && app.canvas.hud_bottom_hovered {
                app.canvas.hud_bottom_hovered = false;
                cx.notify();
            }
        }))
        .on_mouse_move(cx.listener(|app, event: &MouseMoveEvent, window, cx| {
            let vh = window.viewport_size().height.as_f32().max(1.0);
            let my = event.position.y.as_f32();
            let next_bottom_hovered = if my >= vh - MINI_BOTTOM_TRIGGER_HEIGHT {
                true
            } else if my < vh - MINI_BOTTOM_HIDE_HEIGHT {
                false
            } else {
                app.canvas.hud_bottom_hovered
            };
            let mut dirty = false;
            if app.canvas.hud_bottom_hovered != next_bottom_hovered {
                app.canvas.hud_bottom_hovered = next_bottom_hovered;
                dirty = true;
            }

            if let Some((start_x, start_y, start_pan_x, start_pan_y)) = app.canvas.drag_anchor {
                if !event.dragging()
                    || app.phase() == SessionPhase::StageBreak
                    || app.current_frame_image().is_none()
                {
                    app.canvas.drag_anchor = None;
                } else {
                    app.canvas.pan = (
                        start_pan_x + (event.position.x.as_f32() - start_x),
                        start_pan_y + (event.position.y.as_f32() - start_y),
                    );
                }
                dirty = true;
            }

            if dirty {
                cx.notify();
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|app, _event, _window, cx| {
                if app.canvas.drag_anchor.take().is_some() {
                    cx.notify();
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|app, _event, _window, cx| {
                if app.canvas.drag_anchor.take().is_some() {
                    cx.notify();
                }
            }),
        )
        .child(content)
        .when(show_zoom_badge, |el| {
            el.child(
                div()
                    .absolute()
                    .bottom(if bottom_hovered { px(48.0) } else { px(6.0) })
                    .right(px(6.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(theme::RADIUS_SM)
                    .bg(theme::bg_hud_pill())
                    .border_1()
                    .border_color(theme::border_subtle())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_scroll(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .font_family(MONO_FONT)
                            .text_xs()
                            .text_color(theme::text_secondary())
                            .child(format!("{zoom:.1}×")),
                    )
                    .child(
                        widgets::button(
                            "mini-zoom-reset-btn",
                            "1:1",
                            ButtonVariant::Secondary,
                            ButtonSize::Xs,
                        )
                        .on_click(cx.listener(
                            |app, _event, _window, cx| {
                                app.reset_canvas_transform(cx);
                            },
                        )),
                    ),
            )
        })
        .when(!is_break && bottom_hovered, |el| {
            el.child(render_bottom_bar(
                is_paused,
                grayscale_active,
                flip_active,
                cx,
            ))
        })
        .when(is_break, |el| {
            el.child(
                div()
                    .id("mini-break-overlay")
                    .absolute()
                    .inset_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(theme::SPACE_2)
                    .p(theme::SPACE_4)
                    .bg(theme::bg_break_backdrop())
                    .occlude()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::text_primary())
                            .child(format!("阶段 {completed_stage} 完成")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::text_secondary())
                            .child(break_hint),
                    )
                    .child(
                        widgets::button(
                            "mini-continue-break-btn",
                            "继续下一阶段",
                            ButtonVariant::Primary,
                            ButtonSize::Sm,
                        )
                        .on_click(cx.listener(
                            |app, _event, window, cx| {
                                app.continue_from_break(window, cx);
                            },
                        )),
                    ),
            )
        })
}

fn render_bottom_bar(
    is_paused: bool,
    grayscale_active: bool,
    flip_active: bool,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement + use<> {
    let pause_label = if is_paused { "继续" } else { "暂停" };
    let pause_variant = if is_paused {
        ButtonVariant::Warning
    } else {
        ButtonVariant::Secondary
    };
    let grayscale_variant = if grayscale_active {
        ButtonVariant::Primary
    } else {
        ButtonVariant::Secondary
    };
    let flip_variant = if flip_active {
        ButtonVariant::Primary
    } else {
        ButtonVariant::Secondary
    };

    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom(px(8.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .child(
            div()
                .id("mini-bottom-bar")
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .gap(px(4.0))
                .px(px(6.0))
                .py(px(4.0))
                .rounded(theme::RADIUS_XL)
                .bg(theme::bg_hud_pill())
                .border_1()
                .border_color(theme::border_strong())
                .shadow_xl()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .child(
                    widgets::button(
                        "mini-prev-btn",
                        "←",
                        ButtonVariant::Secondary,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(|app, _event, _window, cx| {
                        app.prev_image(cx);
                    })),
                )
                .child(
                    widgets::button("mini-pause-btn", pause_label, pause_variant, ButtonSize::Xs)
                        .on_click(cx.listener(|app, _event, _window, cx| {
                            if app.phase() != SessionPhase::StageBreak {
                                app.toggle_pause(cx);
                            }
                        })),
                )
                .child(
                    widgets::button(
                        "mini-next-btn",
                        "→",
                        ButtonVariant::Secondary,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(|app, _event, window, cx| {
                        app.next_image(window, cx);
                    })),
                )
                .child(
                    widgets::button(
                        "mini-skip-btn",
                        "跳",
                        ButtonVariant::Secondary,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(|app, _event, window, cx| {
                        if app.phase() != SessionPhase::StageBreak {
                            app.skip_image(window, cx);
                        }
                    })),
                )
                .child(
                    widgets::button(
                        "mini-grayscale-btn",
                        "黑白",
                        grayscale_variant,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(|app, _event, _window, cx| {
                        app.toggle_grayscale(cx);
                    })),
                )
                .child(
                    widgets::button("mini-flip-btn", "翻", flip_variant, ButtonSize::Xs).on_click(
                        cx.listener(|app, _event, _window, cx| {
                            app.toggle_flip_horizontal(cx);
                        }),
                    ),
                ),
        )
}
