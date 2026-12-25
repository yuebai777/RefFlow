use gpui::prelude::FluentBuilder;
use gpui::{
    Context, CursorStyle, FontWeight, InteractiveElement, IntoElement, MouseButton, ObjectFit,
    ParentElement, StatefulInteractiveElement, Styled, StyledImage, Window, div, img, px, rgba,
};

use crate::app_state::RefFlowApp;
use crate::ui::theme;
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

const MIN_ZOOM: f32 = 0.1;
const MAX_ZOOM: f32 = 20.0;
const ZOOM_IN_FACTOR: f32 = 1.12;
const ZOOM_OUT_FACTOR: f32 = 0.89;

fn clamp_zoom(zoom: f32) -> f32 {
    if zoom.is_finite() {
        zoom.clamp(MIN_ZOOM, MAX_ZOOM)
    } else {
        1.0
    }
}

fn contain_fit_size(img_w: f32, img_h: f32, max_w: f32, max_h: f32) -> (f32, f32) {
    let safe_max_w = max_w.max(1.0);
    let safe_max_h = max_h.max(1.0);
    if !img_w.is_finite() || !img_h.is_finite() || img_w <= 0.0 || img_h <= 0.0 {
        return (safe_max_w, safe_max_h);
    }
    let scale = (safe_max_w / img_w).min(safe_max_h / img_h);
    ((img_w * scale).max(1.0), (img_h * scale).max(1.0))
}

/// Renders the fullscreen Lightbox preview overlay (`0.1x–20x` wheel zoom + drag pan).
pub fn render_lightbox(
    app: &mut RefFlowApp,
    window: &mut Window,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let zoom = clamp_zoom(app.lightbox.zoom);
    let (pan_x, pan_y) = app.lightbox.pan;
    let is_dragging = app.lightbox.drag_anchor.is_some();
    let is_loading = app.lightbox.is_loading;
    let load_error = app.lightbox.load_error.clone();
    let image = app.lightbox.image.clone();
    let has_image = image.is_some();

    let item_name = app
        .lightbox
        .item
        .as_ref()
        .map_or_else(|| "图片预览".to_string(), |i| i.name.clone());
    let item_path = app.lightbox.item.as_ref().and_then(|i| i.path.clone());

    let viewport = window.viewport_size();
    let vp_w = viewport.width.as_f32().max(1.0);
    let vp_h = viewport.height.as_f32().max(1.0);

    let canvas_content = if let Some(render_img) = image {
        let frame_size = render_img.size(0);
        let (base_w, base_h) = contain_fit_size(
            frame_size.width.0 as f32,
            frame_size.height.0 as f32,
            (vp_w - 48.0).max(160.0),
            (vp_h - 128.0).max(160.0),
        );
        let scaled_w = base_w * zoom;
        let scaled_h = base_h * zoom;
        let left = (vp_w - scaled_w) * 0.5 + pan_x;
        let top = (vp_h - scaled_h) * 0.5 + pan_y;

        div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(scaled_w))
            .h(px(scaled_h))
            .child(
                img(render_img)
                    .w(px(scaled_w))
                    .h(px(scaled_h))
                    .object_fit(ObjectFit::Contain),
            )
            .into_any_element()
    } else if is_loading {
        div()
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .p(theme::SPACE_6)
            .child(
                widgets::card()
                    .max_w(px(360.0))
                    .items_center()
                    .gap(theme::SPACE_2)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::text_primary())
                            .child("正在解码原图..."),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .text_center()
                            .truncate()
                            .child(item_name.clone()),
                    ),
            )
            .into_any_element()
    } else {
        let err_msg = load_error.unwrap_or_else(|| "未找到可预览的图像内容".to_string());
        div()
            .w_full()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .p(theme::SPACE_6)
            .child(
                widgets::card()
                    .max_w(px(460.0))
                    .items_center()
                    .gap(theme::SPACE_2)
                    .border_color(theme::border_red())
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::text_primary())
                            .child("无法预览原图"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::accent_amber())
                            .text_center()
                            .child(err_msg),
                    )
                    .when_some(item_path.clone(), |el, path_str| {
                        el.child(
                            div()
                                .w_full()
                                .max_w(px(400.0))
                                .text_xs()
                                .text_color(theme::text_muted())
                                .text_center()
                                .truncate()
                                .child(path_str),
                        )
                    }),
            )
            .into_any_element()
    };

    let top_close_btn = div()
        .absolute()
        .top(px(16.0))
        .right(px(16.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_scroll(|_, _, cx| {
            cx.stop_propagation();
        })
        .child(
            widgets::button(
                "lightbox-top-close",
                "✕",
                ButtonVariant::Secondary,
                ButtonSize::Sm,
            )
            .on_click(cx.listener(|app, _, _, cx| {
                app.close_modal(cx);
            })),
        );

    let zoom_out_btn = widgets::button(
        "lightbox-zoom-out",
        "−",
        ButtonVariant::Ghost,
        ButtonSize::Xs,
    )
    .on_click(cx.listener(|app, _, _, cx| {
        app.lightbox.zoom = clamp_zoom(clamp_zoom(app.lightbox.zoom) * ZOOM_OUT_FACTOR);
        cx.notify();
    }));

    let zoom_badge = div()
        .min_w(px(54.0))
        .px(theme::SPACE_2)
        .py(px(2.0))
        .rounded(theme::RADIUS_SM)
        .bg(theme::bg_control())
        .border_1()
        .border_color(theme::border_subtle())
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::text_primary())
        .text_center()
        .whitespace_nowrap()
        .child(format!("{:.0}%", zoom * 100.0));

    let zoom_in_btn = widgets::button(
        "lightbox-zoom-in",
        "+",
        ButtonVariant::Ghost,
        ButtonSize::Xs,
    )
    .on_click(cx.listener(|app, _, _, cx| {
        app.lightbox.zoom = clamp_zoom(clamp_zoom(app.lightbox.zoom) * ZOOM_IN_FACTOR);
        cx.notify();
    }));

    let reset_btn = widgets::button(
        "lightbox-reset-btn",
        "1:1",
        ButtonVariant::Secondary,
        ButtonSize::Xs,
    )
    .on_click(cx.listener(|app, _, _, cx| {
        app.lightbox.zoom = 1.0;
        app.lightbox.pan = (0.0, 0.0);
        app.lightbox.drag_anchor = None;
        cx.notify();
    }));

    let path_for_reveal = item_path.clone();
    let reveal_btn = widgets::button(
        "lightbox-reveal-btn",
        "打开目录",
        ButtonVariant::Ghost,
        ButtonSize::Sm,
    )
    .when(path_for_reveal.is_none(), |el| {
        el.opacity(0.4).cursor_default()
    })
    .when_some(path_for_reveal, |el, path_str| {
        el.on_click(cx.listener(move |app, _, _, cx| {
            app.reveal_item_in_folder(&path_str, cx);
        }))
    });

    let path_for_copy = item_path;
    let copy_btn = widgets::button(
        "lightbox-copy-btn",
        "复制图片",
        ButtonVariant::Ghost,
        ButtonSize::Sm,
    )
    .when(path_for_copy.is_none(), |el| {
        el.opacity(0.4).cursor_default()
    })
    .when_some(path_for_copy, |el, path_str| {
        el.on_click(cx.listener(move |app, _, _, cx| {
            app.copy_item_image(&path_str, cx);
        }))
    });

    let close_btn = widgets::button(
        "lightbox-close-btn",
        "关闭 (Esc)",
        ButtonVariant::Secondary,
        ButtonSize::Sm,
    )
    .on_click(cx.listener(|app, _, _, cx| {
        app.close_modal(cx);
    }));

    let floating_bar = div()
        .absolute()
        .bottom(px(20.0))
        .left(px(0.0))
        .right(px(0.0))
        .flex()
        .justify_center()
        .px(theme::SPACE_4)
        .child(
            div()
                .id("lightbox-toolbar")
                .flex()
                .flex_row()
                .items_center()
                .gap(theme::SPACE_2)
                .px(theme::SPACE_3)
                .py(theme::SPACE_2)
                .rounded(theme::RADIUS_XL)
                .bg(theme::bg_hud_pill())
                .border_1()
                .border_color(theme::border_strong())
                .shadow_2xl()
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .on_scroll(|_, _, cx| {
                    cx.stop_propagation();
                })
                .child(
                    div()
                        .max_w(px(240.0))
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::text_primary())
                        .truncate()
                        .child(item_name),
                )
                .child(widgets::divider_v(px(18.0)))
                .child(zoom_out_btn)
                .child(zoom_badge)
                .child(zoom_in_btn)
                .child(reset_btn)
                .child(widgets::divider_v(px(18.0)))
                .child(reveal_btn)
                .child(copy_btn)
                .child(close_btn),
        );

    div()
        .id("lightbox-overlay")
        .absolute()
        .inset_0()
        .bg(rgba(0x000000e8))
        .overflow_hidden()
        .occlude()
        .when(has_image && is_dragging, |el| {
            el.cursor(CursorStyle::ClosedHand)
        })
        .when(has_image && !is_dragging, |el| {
            el.cursor(CursorStyle::OpenHand)
        })
        .on_scroll(cx.listener(|app, event: &gpui::ScrollEvent, window, cx| {
            let line_height = window.line_height();
            let dy = event.delta.pixel_delta(line_height).y.as_f32();
            if dy.abs() > f32::EPSILON {
                let current = clamp_zoom(app.lightbox.zoom);
                let factor = if dy > 0.0 {
                    ZOOM_IN_FACTOR
                } else {
                    ZOOM_OUT_FACTOR
                };
                let next = clamp_zoom(current * factor);
                if (next - app.lightbox.zoom).abs() > f32::EPSILON {
                    app.lightbox.zoom = next;
                    cx.notify();
                }
            }
            cx.stop_propagation();
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|app, event: &gpui::MouseDownEvent, _, cx| {
                if app.lightbox.image.is_none() {
                    return;
                }
                if event.click_count >= 2 {
                    app.lightbox.zoom = 1.0;
                    app.lightbox.pan = (0.0, 0.0);
                    app.lightbox.drag_anchor = None;
                    cx.notify();
                    return;
                }
                app.lightbox.drag_anchor = Some((
                    event.position.x.as_f32(),
                    event.position.y.as_f32(),
                    app.lightbox.pan.0,
                    app.lightbox.pan.1,
                ));
                cx.notify();
            }),
        )
        .on_mouse_move(cx.listener(|app, event: &gpui::MouseMoveEvent, _, cx| {
            if let Some((start_x, start_y, start_pan_x, start_pan_y)) = app.lightbox.drag_anchor {
                if event.pressed_button == Some(MouseButton::Left) {
                    let dx = event.position.x.as_f32() - start_x;
                    let dy = event.position.y.as_f32() - start_y;
                    app.lightbox.pan = (start_pan_x + dx, start_pan_y + dy);
                    cx.notify();
                } else {
                    app.lightbox.drag_anchor = None;
                    cx.notify();
                }
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|app, _, _, cx| {
                if app.lightbox.drag_anchor.take().is_some() {
                    cx.notify();
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|app, _, _, cx| {
                if app.lightbox.drag_anchor.take().is_some() {
                    cx.notify();
                }
            }),
        )
        .child(canvas_content)
        .child(top_close_btn)
        .child(floating_bar)
}
