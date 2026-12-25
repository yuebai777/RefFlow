use std::sync::Arc;
use std::time::Instant;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, ClickEvent, Context, Div, ElementId, FontWeight, Hsla, InteractiveElement,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit,
    ParentElement, RenderImage, ScrollEvent, SharedString, Stateful, StatefulInteractiveElement,
    Styled, StyledImage, Window, div, img, px, rgba,
};
use refflow_core::{FitMode, LibraryItem, Milestone, SessionPhase, TimerUrgency, format_mm_ss};

use crate::app_state::RefFlowApp;
use crate::ui::theme;
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

const ZOOM_MIN: f32 = 0.2;
const ZOOM_MAX: f32 = 12.0;
const ZOOM_WHEEL_IN: f32 = 1.1;
const ZOOM_WHEEL_OUT: f32 = 0.9;
const ZOOM_BTN_IN: f32 = 1.25;
const ZOOM_BTN_OUT: f32 = 0.8;
const SCROLL_LINE_HEIGHT_PX: f32 = 24.0;
const TOP_TRIGGER_HEIGHT_PX: f32 = 60.0;
const TOP_KEEP_HEIGHT_PX: f32 = 100.0;
const BOTTOM_TRIGGER_HEIGHT_PX: f32 = 84.0;
const BOTTOM_HIDE_HEIGHT_PX: f32 = 104.0;
const CONTEXT_MENU_WIDTH_PX: f32 = 192.0;
const CONTEXT_MENU_HEIGHT_PX: f32 = 260.0;
const CONTEXT_MENU_EDGE_PAD_PX: f32 = 8.0;
const MONO_FONT: &str = "Consolas";

/// Renders the pure-black fullscreen immersive playback canvas along with its
/// floating timer HUD, hover bottom control bar, zoom pill, stage-break overlay,
/// and right-click context menu.
///
/// Per AGENTS.md red line #7, `SessionPhase::Paused` never blurs or dims the
/// reference image — only a subtle `"PAUSED"` pill appears in the top HUD.
pub fn render_player(
    app: &mut RefFlowApp,
    window: &mut Window,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let now = Instant::now();
    let phase = app.timer.phase();
    let is_break = phase == SessionPhase::StageBreak;
    let is_paused = phase == SessionPhase::Paused;
    let is_infinite = app.timer.is_infinite();
    let remaining_secs = app.timer.remaining_secs(now);
    let progress_ratio = app.timer.progress_ratio(now);
    let urgency = app.timer.urgency(now);
    let is_pulsing = !is_infinite && app.timer.should_pulse(now);
    let milestone = app.canvas.milestone_flash.map(|(m, _)| m);

    let zoom = sanitize_zoom(app.canvas.zoom);
    let pan = app.canvas.pan;
    let is_dragging = app.canvas.drag_anchor.is_some();
    let fit_mode = app.data.settings.fit_mode;
    let grayscale = app.data.settings.grayscale;
    let effective_flip = app.effective_flip_horizontal();
    let is_class_mode = app.data.settings.is_class_mode;
    let auto_continue = app.data.settings.auto_continue;
    let next_stage_index = app.next_stage_index;
    let titlebar_visible = app.canvas.hud_titlebar_visible;
    let bottom_hovered = app.canvas.hud_bottom_hovered;
    let show_zoom_pill =
        !is_break && ((zoom - 1.0).abs() > 0.01 || pan.0.abs() > 1.0 || pan.1.abs() > 1.0);

    let total_count = app.session_queue.len();
    let current_index = app.current_index;
    let current_item = app.current_session_item().cloned();
    let current_file = current_item.as_ref().map(|item| item.file.clone());
    let current_stage_index = current_item.as_ref().and_then(|item| item.stage_index);

    let frame_image = app.current_frame_image();
    let has_image = frame_image.is_some();
    let frame_loading = app.canvas.frame_loading;
    let frame_error = app.canvas.frame_error.clone();
    let context_menu_pos = if is_break {
        None
    } else {
        app.canvas.context_menu_pos
    };

    let viewport = window.viewport_size();
    let vw = viewport.width.as_f32().max(1.0);
    let vh = viewport.height.as_f32().max(1.0);

    let stage_content = render_stage_image(
        frame_image,
        frame_loading,
        frame_error,
        current_file.as_ref(),
        fit_mode,
        zoom,
        pan,
        vw,
        vh,
        cx,
    );

    let top_hud = render_top_hud(
        is_infinite,
        is_paused,
        remaining_secs,
        progress_ratio,
        urgency,
        is_pulsing,
        milestone,
        grayscale,
        effective_flip,
        is_class_mode,
        current_stage_index,
        current_index,
        total_count,
        titlebar_visible,
        cx,
    );

    div()
        .id("player-canvas")
        .relative()
        .size_full()
        .overflow_hidden()
        .bg(theme::bg_canvas())
        .text_color(theme::text_primary())
        .when(is_dragging && !is_break && has_image, |el| {
            el.cursor_grabbing()
        })
        .when(!is_dragging && !is_break && has_image, |el| {
            el.cursor_grab()
        })
        .on_hover(cx.listener(|app, hovered: &bool, _window, cx| {
            if !*hovered && app.canvas.hud_bottom_hovered {
                app.canvas.hud_bottom_hovered = false;
                cx.notify();
            }
        }))
        .on_mouse_move(cx.listener(|app, event: &MouseMoveEvent, window, cx| {
            let mx = event.position.x.as_f32();
            let my = event.position.y.as_f32();
            let vh = window.viewport_size().height.as_f32().max(1.0);
            let near_top = my <= TOP_TRIGGER_HEIGHT_PX
                || (app.canvas.hud_titlebar_visible && my <= TOP_KEEP_HEIGHT_PX);
            app.on_pointer_near_top(near_top, cx);

            let next_bottom_hovered = if my >= vh - BOTTOM_TRIGGER_HEIGHT_PX {
                true
            } else if my < vh - BOTTOM_HIDE_HEIGHT_PX {
                false
            } else {
                app.canvas.hud_bottom_hovered
            };
            let mut dirty = false;
            if app.canvas.hud_bottom_hovered != next_bottom_hovered {
                app.canvas.hud_bottom_hovered = next_bottom_hovered;
                dirty = true;
            }

            if let Some((anchor_x, anchor_y, pan_x0, pan_y0)) = app.canvas.drag_anchor {
                if event.dragging()
                    && app.timer.phase() != SessionPhase::StageBreak
                    && app.current_frame_image().is_some()
                {
                    app.canvas.pan = (pan_x0 + (mx - anchor_x), pan_y0 + (my - anchor_y));
                } else {
                    app.canvas.drag_anchor = None;
                }
                dirty = true;
            }

            if dirty {
                cx.notify();
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|app, event: &MouseDownEvent, _window, cx| {
                if app.canvas.context_menu_pos.take().is_some() {
                    app.canvas.drag_anchor = None;
                    cx.notify();
                    return;
                }
                if app.timer.phase() == SessionPhase::StageBreak {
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
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|app, _event: &MouseUpEvent, _window, cx| {
                if app.canvas.drag_anchor.take().is_some() {
                    cx.notify();
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|app, _event: &MouseUpEvent, _window, cx| {
                if app.canvas.drag_anchor.take().is_some() {
                    cx.notify();
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|app, event: &MouseDownEvent, _window, cx| {
                if app.timer.phase() == SessionPhase::StageBreak {
                    return;
                }
                app.canvas.drag_anchor = None;
                app.canvas.context_menu_pos =
                    Some((event.position.x.as_f32(), event.position.y.as_f32()));
                cx.notify();
            }),
        )
        .on_scroll(cx.listener(|app, event: &ScrollEvent, _window, cx| {
            if app.timer.phase() == SessionPhase::StageBreak {
                return;
            }
            let dy = event
                .delta
                .pixel_delta(px(SCROLL_LINE_HEIGHT_PX))
                .y
                .as_f32();
            let factor = if dy > 0.0 {
                ZOOM_WHEEL_IN
            } else if dy < 0.0 {
                ZOOM_WHEEL_OUT
            } else {
                return;
            };
            apply_zoom(app, factor, cx);
        }))
        .child(stage_content)
        .when(!is_break, |el| el.child(top_hud))
        .when(!is_break && bottom_hovered, |el| {
            el.child(render_bottom_bar(is_paused, current_index, cx))
        })
        .when(show_zoom_pill, |el| el.child(render_zoom_bar(zoom, cx)))
        .when(is_break, |el| {
            el.child(render_stage_break_overlay(
                next_stage_index,
                auto_continue,
                remaining_secs,
                progress_ratio,
                cx,
            ))
        })
        .when_some(context_menu_pos, |el, (mx, my)| {
            el.child(render_context_menu(
                (mx, my),
                (vw, vh),
                current_file.clone(),
                grayscale,
                effective_flip,
                cx,
            ))
        })
}

fn sanitize_zoom(zoom: f32) -> f32 {
    if zoom.is_finite() {
        zoom.clamp(ZOOM_MIN, ZOOM_MAX)
    } else {
        1.0
    }
}

fn apply_zoom(app: &mut RefFlowApp, factor: f32, cx: &mut Context<RefFlowApp>) {
    let next = (sanitize_zoom(app.canvas.zoom) * factor).clamp(ZOOM_MIN, ZOOM_MAX);
    app.canvas.zoom = next;
    cx.notify();
}

fn stop_pointer_to_canvas(el: Div) -> Div {
    el.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_scroll(|_, _, cx| cx.stop_propagation())
}

fn urgency_color(urgency: TimerUrgency) -> Hsla {
    match urgency {
        TimerUrgency::Normal => theme::text_primary(),
        TimerUrgency::Warning => theme::accent_yellow(),
        TimerUrgency::Urgent => theme::accent_orange(),
        TimerUrgency::Critical => theme::danger_red(),
    }
}

fn milestone_style(milestone: Milestone) -> (&'static str, Hsla, Hsla, Hsla) {
    match milestone {
        Milestone::Half => (
            "50%",
            theme::accent_yellow(),
            rgba(0xeab3082e).into(),
            rgba(0xeab308a6).into(),
        ),
        Milestone::Quarter => (
            "25%",
            theme::accent_orange(),
            rgba(0xf973162e).into(),
            rgba(0xf97316a6).into(),
        ),
        Milestone::Tenth => (
            "10%",
            theme::danger_red(),
            theme::danger_red_soft(),
            rgba(0xef4444cc).into(),
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn render_stage_image(
    frame_image: Option<Arc<RenderImage>>,
    frame_loading: bool,
    frame_error: Option<String>,
    current_file: Option<&LibraryItem>,
    fit_mode: FitMode,
    zoom: f32,
    pan: (f32, f32),
    canvas_w: f32,
    canvas_h: f32,
    cx: &mut Context<RefFlowApp>,
) -> AnyElement {
    if let Some(image) = frame_image {
        let natural = image.size(0);
        let nat_w = natural.width.0.max(1) as f32;
        let nat_h = natural.height.0.max(1) as f32;
        let base_scale = match fit_mode {
            FitMode::Contain => (canvas_w / nat_w).min(canvas_h / nat_h),
            FitMode::Cover => (canvas_w / nat_w).max(canvas_h / nat_h),
        };
        let draw_w = (nat_w * base_scale * zoom).max(1.0);
        let draw_h = (nat_h * base_scale * zoom).max(1.0);
        let img_left = (canvas_w - draw_w) * 0.5 + pan.0;
        let img_top = (canvas_h - draw_h) * 0.5 + pan.1;

        return div()
            .absolute()
            .inset_0()
            .child(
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
                    ),
            )
            .when(frame_loading, |el| {
                el.child(
                    div()
                        .absolute()
                        .bottom(px(72.0))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(widgets::badge(
                            "加载中…",
                            theme::text_secondary(),
                            theme::bg_hud_pill(),
                            Some(theme::border_subtle()),
                        )),
                )
            })
            .into_any_element();
    }

    if let Some(error_msg) = frame_error {
        let file_name = current_file
            .map(|f| f.name.as_str())
            .filter(|n| !n.is_empty())
            .unwrap_or("未知文件")
            .to_string();

        let error_card = stop_pointer_to_canvas(
            widgets::card()
                .w(px(400.0))
                .items_center()
                .gap(theme::SPACE_3)
                .border_color(theme::border_red())
                .shadow_2xl()
                .child(
                    div()
                        .w(px(44.0))
                        .h(px(44.0))
                        .rounded(theme::RADIUS_PILL)
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(theme::danger_red_soft())
                        .border_1()
                        .border_color(theme::border_red())
                        .text_lg()
                        .text_color(theme::danger_red())
                        .child("!"),
                )
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text_primary())
                        .child("无法加载当前图片"),
                )
                .child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(theme::text_secondary())
                        .text_center()
                        .child(file_name),
                )
                .child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(theme::text_muted())
                        .text_center()
                        .child(error_msg),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(theme::SPACE_2)
                        .pt(theme::SPACE_1)
                        .child(
                            widgets::button(
                                "player-err-replace",
                                "随机替换当前图",
                                ButtonVariant::Primary,
                                ButtonSize::Sm,
                            )
                            .on_click(cx.listener(
                                |app, _event: &ClickEvent, _window, cx| {
                                    app.replace_current_image(cx);
                                },
                            )),
                        )
                        .child(
                            widgets::button(
                                "player-err-skip",
                                "跳过 (S)",
                                ButtonVariant::Secondary,
                                ButtonSize::Sm,
                            )
                            .on_click(cx.listener(
                                |app, _event: &ClickEvent, window, cx| {
                                    app.skip_image(window, cx);
                                },
                            )),
                        ),
                ),
        );

        return div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(theme::SPACE_6)
            .child(error_card)
            .into_any_element();
    }

    let placeholder_text = if frame_loading {
        "正在解码参考图…"
    } else {
        "暂无可显示的参考图"
    };

    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .px(theme::SPACE_4)
                .py(theme::SPACE_2)
                .rounded(theme::RADIUS_PILL)
                .bg(theme::bg_hud_pill())
                .border_1()
                .border_color(theme::border_subtle())
                .text_sm()
                .text_color(theme::text_muted())
                .child(placeholder_text),
        )
        .into_any_element()
}

fn hud_toggle_pill(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(24.0))
        .px(px(8.0))
        .rounded(theme::RADIUS_SM)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .whitespace_nowrap()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .border_1()
        .when(active, |el| {
            el.bg(theme::accent_blue_soft())
                .border_color(theme::border_blue())
                .text_color(theme::accent_blue())
                .hover(|h| h.bg(rgba(0x3b82f638)))
        })
        .when(!active, |el| {
            el.bg(theme::bg_control())
                .border_color(theme::border_subtle())
                .text_color(theme::text_secondary())
                .hover(|h| {
                    h.bg(theme::bg_control_hover())
                        .text_color(theme::text_primary())
                })
        })
        .active(|a| a.opacity(0.85))
        .child(label.into())
}

#[allow(clippy::too_many_arguments)]
fn render_top_hud(
    is_infinite: bool,
    is_paused: bool,
    remaining_secs: u32,
    progress_ratio: f32,
    urgency: TimerUrgency,
    is_pulsing: bool,
    milestone: Option<Milestone>,
    grayscale: bool,
    effective_flip: bool,
    is_class_mode: bool,
    current_stage_index: Option<usize>,
    current_index: usize,
    total_count: usize,
    titlebar_visible: bool,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement + use<> {
    let top_offset = if titlebar_visible { px(52.0) } else { px(12.0) };

    let time_label = if is_infinite {
        "∞".to_string()
    } else {
        format_mm_ss(remaining_secs)
    };
    let timer_fg = if is_infinite {
        theme::text_primary()
    } else {
        urgency_color(urgency)
    };
    let is_critical = !is_infinite && urgency == TimerUrgency::Critical;

    let (capsule_bg, capsule_border) = if is_critical && is_pulsing {
        (rgba(0x7f1d1d4d).into(), rgba(0xef4444f2).into())
    } else if is_critical {
        (theme::bg_hud_pill(), theme::border_red())
    } else if is_paused {
        (theme::bg_hud_pill(), theme::border_amber())
    } else {
        (theme::bg_hud_pill(), theme::border_subtle())
    };

    let bar_ratio = if is_infinite { 0.0 } else { progress_ratio };
    let bar_color = if is_infinite {
        theme::border_strong()
    } else {
        timer_fg
    };
    let left_opacity = if is_paused || is_critical || titlebar_visible {
        1.0
    } else {
        0.65
    };
    let right_opacity = if titlebar_visible { 1.0 } else { 0.65 };

    let left_capsule = stop_pointer_to_canvas(div())
        .id("player-hud-left")
        .flex()
        .flex_col()
        .gap(px(4.0))
        .px(px(10.0))
        .py(px(5.0))
        .rounded(theme::RADIUS_LG)
        .bg(capsule_bg)
        .border_1()
        .border_color(capsule_border)
        .shadow_xl()
        .opacity(left_opacity)
        .hover(|h| h.opacity(1.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .text_color(timer_fg)
                        .whitespace_nowrap()
                        .child(time_label),
                )
                .when_some(milestone, |el, m| {
                    let (text, fg, bg, border) = milestone_style(m);
                    el.child(widgets::badge(text, fg, bg, Some(border)))
                })
                .when(is_paused, |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded(theme::RADIUS_PILL)
                            .bg(theme::accent_amber_soft())
                            .border_1()
                            .border_color(theme::border_amber())
                            .flex_shrink_0()
                            .child(
                                div()
                                    .w(px(5.0))
                                    .h(px(5.0))
                                    .rounded(theme::RADIUS_PILL)
                                    .bg(theme::accent_amber())
                                    .flex_shrink_0(),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme::accent_amber())
                                    .whitespace_nowrap()
                                    .child("PAUSED"),
                            ),
                    )
                })
                .when(titlebar_visible, |el| {
                    el.when(!is_infinite, |el| {
                        el.child(
                            widgets::button(
                                "player-time-minus",
                                "-15s",
                                ButtonVariant::Secondary,
                                ButtonSize::Xs,
                            )
                            .on_click(cx.listener(
                                |app, _event: &ClickEvent, _window, cx| {
                                    app.adjust_time(-15, cx);
                                },
                            )),
                        )
                        .child(
                            widgets::button(
                                "player-time-plus",
                                "+15s",
                                ButtonVariant::Secondary,
                                ButtonSize::Xs,
                            )
                            .on_click(cx.listener(
                                |app, _event: &ClickEvent, _window, cx| {
                                    app.adjust_time(15, cx);
                                },
                            )),
                        )
                    })
                    .child(widgets::divider_v(px(14.0)))
                    .child(
                        hud_toggle_pill("player-toggle-grayscale", "黑白", grayscale).on_click(
                            cx.listener(|app, _event: &ClickEvent, _window, cx| {
                                app.toggle_grayscale(cx);
                            }),
                        ),
                    )
                    .child(
                        hud_toggle_pill("player-toggle-flip", "翻转", effective_flip).on_click(
                            cx.listener(|app, _event: &ClickEvent, _window, cx| {
                                app.toggle_flip_horizontal(cx);
                            }),
                        ),
                    )
                }),
        )
        .child(widgets::progress_bar(bar_ratio, bar_color, px(2.0)));

    let counter_label = if total_count == 0 {
        "0 / 0".to_string()
    } else {
        format!("{} / {}", current_index + 1, total_count)
    };

    let right_capsule = stop_pointer_to_canvas(div())
        .id("player-hud-right")
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .px(px(10.0))
        .py(px(5.0))
        .rounded(theme::RADIUS_LG)
        .bg(theme::bg_hud_pill())
        .border_1()
        .border_color(theme::border_subtle())
        .shadow_xl()
        .opacity(right_opacity)
        .hover(|h| h.opacity(1.0))
        .when(is_class_mode, |el| {
            el.when_some(current_stage_index, |el, stage_no| {
                el.child(widgets::badge(
                    format!("阶段{stage_no}"),
                    theme::accent_purple(),
                    theme::accent_purple_soft(),
                    Some(theme::border_purple()),
                ))
            })
        })
        .child(
            div()
                .font_family(MONO_FONT)
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::text_primary())
                .whitespace_nowrap()
                .child(counter_label),
        )
        .when(titlebar_visible, |el| {
            el.child(widgets::divider_v(px(14.0))).child(
                widgets::button(
                    "player-mini-btn",
                    "迷你",
                    ButtonVariant::Secondary,
                    ButtonSize::Xs,
                )
                .on_click(cx.listener(|app, _event: &ClickEvent, window, cx| {
                    app.toggle_mini_mode(window, cx);
                })),
            )
        });

    div()
        .absolute()
        .top(top_offset)
        .left(theme::SPACE_3)
        .right(theme::SPACE_3)
        .flex()
        .flex_row()
        .items_start()
        .justify_between()
        .gap(theme::SPACE_3)
        .child(left_capsule)
        .child(right_capsule)
}

fn render_bottom_bar(
    is_paused: bool,
    current_index: usize,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement + use<> {
    let pause_label = if is_paused { "继续" } else { "暂停" };
    let pause_variant = if is_paused {
        ButtonVariant::Warning
    } else {
        ButtonVariant::Secondary
    };

    let controls_capsule = stop_pointer_to_canvas(div())
        .id("player-bottom-controls")
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .px(px(10.0))
        .py(px(6.0))
        .rounded(theme::RADIUS_XL)
        .bg(theme::bg_hud_pill())
        .border_1()
        .border_color(theme::border_strong())
        .shadow_xl()
        .child(
            widgets::button(
                "player-stop-btn",
                "退出",
                ButtonVariant::Danger,
                ButtonSize::Sm,
            )
            .on_click(cx.listener(|app, _event: &ClickEvent, window, cx| {
                app.stop_session_to_setup(window, cx);
            })),
        )
        .child(widgets::divider_v(px(16.0)))
        .child(
            widgets::button(
                "player-prev-btn",
                "←",
                ButtonVariant::Secondary,
                ButtonSize::Sm,
            )
            .when(current_index == 0, |el| el.opacity(0.45))
            .on_click(cx.listener(|app, _event: &ClickEvent, _window, cx| {
                app.prev_image(cx);
            })),
        )
        .child(
            widgets::button(
                "player-pause-btn",
                pause_label,
                pause_variant,
                ButtonSize::Sm,
            )
            .on_click(cx.listener(|app, _event: &ClickEvent, _window, cx| {
                app.toggle_pause(cx);
            })),
        )
        .child(
            widgets::button(
                "player-next-btn",
                "→",
                ButtonVariant::Primary,
                ButtonSize::Sm,
            )
            .on_click(cx.listener(|app, _event: &ClickEvent, window, cx| {
                app.next_image(window, cx);
            })),
        )
        .child(
            widgets::button(
                "player-skip-btn",
                "跳过",
                ButtonVariant::Ghost,
                ButtonSize::Sm,
            )
            .border_1()
            .border_color(theme::border_subtle())
            .on_click(cx.listener(|app, _event: &ClickEvent, window, cx| {
                app.skip_image(window, cx);
            })),
        );

    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom(px(16.0))
        .flex()
        .flex_row()
        .justify_center()
        .child(controls_capsule)
}

fn render_zoom_bar(zoom: f32, cx: &mut Context<RefFlowApp>) -> impl IntoElement {
    let pct_label = format!("{:.0}%", zoom * 100.0);

    div()
        .absolute()
        .right(theme::SPACE_4)
        .bottom(px(16.0))
        .child(
            stop_pointer_to_canvas(div())
                .id("player-zoom-bar")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .px(px(8.0))
                .py(px(4.0))
                .rounded(theme::RADIUS_LG)
                .bg(theme::bg_hud_pill())
                .border_1()
                .border_color(theme::border_subtle())
                .shadow_xl()
                .opacity(0.85)
                .hover(|h| h.opacity(1.0))
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text_primary())
                        .whitespace_nowrap()
                        .px(px(2.0))
                        .child(pct_label),
                )
                .child(
                    widgets::button(
                        "player-zoom-out",
                        "−",
                        ButtonVariant::Secondary,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(
                        |app, _event: &ClickEvent, _window, cx| {
                            apply_zoom(app, ZOOM_BTN_OUT, cx);
                        },
                    )),
                )
                .child(
                    widgets::button(
                        "player-zoom-in",
                        "+",
                        ButtonVariant::Secondary,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(
                        |app, _event: &ClickEvent, _window, cx| {
                            apply_zoom(app, ZOOM_BTN_IN, cx);
                        },
                    )),
                )
                .child(
                    widgets::button(
                        "player-zoom-reset",
                        "1:1",
                        ButtonVariant::Secondary,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(
                        |app, _event: &ClickEvent, _window, cx| {
                            app.reset_canvas_transform(cx);
                        },
                    )),
                ),
        )
}

fn render_stage_break_overlay(
    next_stage_index: usize,
    auto_continue: bool,
    remaining_secs: u32,
    progress_ratio: f32,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let completed_stage = next_stage_index.saturating_sub(1);

    let break_card = stop_pointer_to_canvas(
        widgets::card()
            .w(px(440.0))
            .p(theme::SPACE_6)
            .items_center()
            .gap(theme::SPACE_4)
            .border_color(theme::border_strong())
            .shadow_2xl()
            .child(
                div()
                    .w(px(56.0))
                    .h(px(56.0))
                    .rounded(theme::RADIUS_PILL)
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(theme::accent_amber_soft())
                    .border_1()
                    .border_color(theme::border_amber())
                    .text_2xl()
                    .text_color(theme::accent_amber())
                    .child("🔔"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme::text_primary())
                            .child(format!("阶段 {completed_stage} 完成！")),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme::text_secondary())
                            .child(format!("即将进入阶段 {next_stage_index}")),
                    ),
            )
            .when(auto_continue, |el| {
                el.child(
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(theme::SPACE_2)
                        .py(theme::SPACE_2)
                        .px(theme::SPACE_4)
                        .rounded(theme::RADIUS_LG)
                        .bg(theme::bg_app())
                        .border_1()
                        .border_color(theme::border_subtle())
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_3xl()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::accent_amber())
                                .child(format_mm_ss(remaining_secs)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child("休息结束自动进入下一阶段"),
                        )
                        .child(widgets::progress_bar(
                            progress_ratio,
                            theme::accent_amber(),
                            px(4.0),
                        )),
                )
            })
            .when(!auto_continue, |el| {
                el.child(
                    div()
                        .px(theme::SPACE_3)
                        .py(theme::SPACE_2)
                        .rounded(theme::RADIUS_MD)
                        .bg(theme::bg_app())
                        .border_1()
                        .border_color(theme::border_subtle())
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child("已关闭自动继续，准备好后请手动进入下一阶段"),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(theme::SPACE_3)
                    .pt(theme::SPACE_1)
                    .child(
                        widgets::button(
                            "player-break-continue",
                            "立即继续 (Space/Enter)",
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                        )
                        .on_click(cx.listener(
                            |app, _event: &ClickEvent, window, cx| {
                                app.continue_from_break(window, cx);
                            },
                        )),
                    )
                    .child(
                        widgets::button(
                            "player-break-stop",
                            "停止练习",
                            ButtonVariant::Secondary,
                            ButtonSize::Md,
                        )
                        .on_click(cx.listener(
                            |app, _event: &ClickEvent, window, cx| {
                                app.stop_session_to_setup(window, cx);
                            },
                        )),
                    ),
            ),
    );

    stop_pointer_to_canvas(
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(theme::SPACE_6)
            .bg(theme::bg_break_backdrop())
            .occlude(),
    )
    .child(break_card)
}

fn context_menu_item(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .h(px(32.0))
        .px(theme::SPACE_3)
        .flex()
        .flex_row()
        .items_center()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .when(enabled, |el| {
            el.cursor_pointer()
                .text_color(theme::text_primary())
                .hover(|h| h.bg(theme::bg_control_hover()))
                .active(|a| a.bg(theme::accent_blue_soft()))
        })
        .when(!enabled, |el| el.text_color(theme::text_muted()))
        .child(label.into())
}

fn render_context_menu(
    (mx, my): (f32, f32),
    (vw, vh): (f32, f32),
    current_file: Option<LibraryItem>,
    grayscale: bool,
    effective_flip: bool,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let max_x =
        (vw - CONTEXT_MENU_WIDTH_PX - CONTEXT_MENU_EDGE_PAD_PX).max(CONTEXT_MENU_EDGE_PAD_PX);
    let max_y =
        (vh - CONTEXT_MENU_HEIGHT_PX - CONTEXT_MENU_EDGE_PAD_PX).max(CONTEXT_MENU_EDGE_PAD_PX);
    let left = mx.clamp(CONTEXT_MENU_EDGE_PAD_PX, max_x);
    let top = my.clamp(CONTEXT_MENU_EDGE_PAD_PX, max_y);

    let item_for_lightbox = current_file.clone();
    let path_for_reveal = current_file.as_ref().and_then(|item| item.path.clone());
    let path_for_copy = path_for_reveal.clone();

    let can_lightbox = item_for_lightbox.is_some();
    let has_path = path_for_reveal.is_some();
    let grayscale_label = if grayscale {
        "✓ 黑白 (G)"
    } else {
        "黑白 (G)"
    };
    let flip_label = if effective_flip {
        "✓ 翻转 (H)"
    } else {
        "翻转 (H)"
    };

    div()
        .id("player-context-menu")
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(CONTEXT_MENU_WIDTH_PX))
        .py(px(6.0))
        .flex()
        .flex_col()
        .rounded(theme::RADIUS_LG)
        .bg(theme::bg_elevated())
        .border_1()
        .border_color(theme::border_strong())
        .shadow_2xl()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_mouse_down_out(cx.listener(|app, event: &MouseDownEvent, _window, cx| {
            if event.button != MouseButton::Right && app.canvas.context_menu_pos.take().is_some() {
                cx.notify();
            }
        }))
        .child(
            context_menu_item("player-ctx-lightbox", "预览大图", can_lightbox).when_some(
                item_for_lightbox,
                |el, item| {
                    el.on_click(cx.listener(move |app, _event: &ClickEvent, _window, cx| {
                        app.canvas.context_menu_pos = None;
                        app.open_lightbox(item.clone(), cx);
                    }))
                },
            ),
        )
        .child(
            context_menu_item("player-ctx-reveal", "打开文件夹", has_path).when_some(
                path_for_reveal,
                |el, path| {
                    el.on_click(cx.listener(move |app, _event: &ClickEvent, _window, cx| {
                        app.canvas.context_menu_pos = None;
                        app.reveal_item_in_folder(&path, cx);
                        cx.notify();
                    }))
                },
            ),
        )
        .child(
            context_menu_item("player-ctx-copy", "复制图片", has_path).when_some(
                path_for_copy,
                |el, path| {
                    el.on_click(cx.listener(move |app, _event: &ClickEvent, _window, cx| {
                        app.canvas.context_menu_pos = None;
                        app.copy_item_image(&path, cx);
                        cx.notify();
                    }))
                },
            ),
        )
        .child(div().my(px(4.0)).child(widgets::divider_h()))
        .child(
            context_menu_item("player-ctx-replace", "随机替换当前图", true).on_click(cx.listener(
                |app, _event: &ClickEvent, _window, cx| {
                    app.canvas.context_menu_pos = None;
                    app.replace_current_image(cx);
                },
            )),
        )
        .child(div().my(px(4.0)).child(widgets::divider_h()))
        .child(
            context_menu_item("player-ctx-grayscale", grayscale_label, true).on_click(cx.listener(
                |app, _event: &ClickEvent, _window, cx| {
                    app.canvas.context_menu_pos = None;
                    app.toggle_grayscale(cx);
                },
            )),
        )
        .child(
            context_menu_item("player-ctx-flip", flip_label, true).on_click(cx.listener(
                |app, _event: &ClickEvent, _window, cx| {
                    app.canvas.context_menu_pos = None;
                    app.toggle_flip_horizontal(cx);
                },
            )),
        )
        .child(
            context_menu_item("player-ctx-mini", "迷你窗 (M)", true).on_click(cx.listener(
                |app, _event: &ClickEvent, window, cx| {
                    app.canvas.context_menu_pos = None;
                    app.toggle_mini_mode(window, cx);
                    cx.notify();
                },
            )),
        )
}
