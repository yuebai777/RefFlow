use gpui::prelude::FluentBuilder;
use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, ParentElement, Styled, Window,
    WindowControlArea, div, px,
};

use crate::ui::theme;

/// Callbacks wired from the root application view into the custom title bar.
pub struct TitleBarActions<V: 'static> {
    pub on_toggle_pin: fn(&mut V, &mut Window, &mut Context<V>),
    pub on_request_close: fn(&mut V, &mut Window, &mut Context<V>),
}

/// Renders the 40px frameless Dark Zinc title bar:
/// - Full left drag region (`WindowControlArea::Drag`, supports double-click maximize & Win11 Snap)
/// - Right-aligned Pin (Always on Top), divider, Minimize, Maximize/Restore, and Close controls.
pub fn render_titlebar<V: 'static>(
    is_always_on_top: bool,
    is_maximized: bool,
    actions: TitleBarActions<V>,
    cx: &mut Context<V>,
) -> impl IntoElement {
    let on_toggle_pin = actions.on_toggle_pin;
    let on_request_close = actions.on_request_close;

    div()
        .id("custom-titlebar")
        .w_full()
        .h(theme::TITLEBAR_HEIGHT)
        .flex()
        .flex_row()
        .items_center()
        .bg(theme::bg_titlebar())
        .border_b_1()
        .border_color(theme::border_titlebar())
        .child(
            // Native drag region (left & center)
            div()
                .id("titlebar-drag-region")
                .flex_1()
                .h_full()
                .window_control_area(WindowControlArea::Drag),
        )
        .child(
            // Window control buttons (no-drag)
            div()
                .flex()
                .flex_row()
                .items_center()
                .h_full()
                .pr(px(4.0))
                .gap(px(2.0))
                .child(
                    // Always-on-top Pin button
                    div()
                        .id("titlebar-pin-btn")
                        .w(px(36.0))
                        .h(px(28.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_xs()
                        .when(is_always_on_top, |el| {
                            el.bg(theme::control_active_blue())
                                .text_color(theme::text_on_accent())
                        })
                        .when(!is_always_on_top, |el| {
                            el.text_color(theme::text_secondary()).hover(|h| {
                                h.bg(theme::control_hover())
                                    .text_color(theme::text_primary())
                            })
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |view, _event, window, cx| {
                                (on_toggle_pin)(view, window, cx);
                            }),
                        )
                        .child(if is_always_on_top { "PIN" } else { "pin" }),
                )
                .child(
                    // Subtle vertical divider
                    div()
                        .w(px(1.0))
                        .h(px(16.0))
                        .mx(px(4.0))
                        .bg(theme::border_subtle()),
                )
                .child(
                    // Minimize
                    div()
                        .id("titlebar-min-btn")
                        .w(px(36.0))
                        .h(px(28.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_sm()
                        .text_color(theme::text_secondary())
                        .hover(|h| {
                            h.bg(theme::control_hover())
                                .text_color(theme::text_primary())
                        })
                        .on_mouse_down(MouseButton::Left, |_, window, _| {
                            window.minimize_window();
                        })
                        .child("─"),
                )
                .child(
                    // Maximize / Restore
                    div()
                        .id("titlebar-max-btn")
                        .w(px(36.0))
                        .h(px(28.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_sm()
                        .text_color(theme::text_secondary())
                        .hover(|h| {
                            h.bg(theme::control_hover())
                                .text_color(theme::text_primary())
                        })
                        .on_mouse_down(MouseButton::Left, |_, window, _| {
                            window.zoom_window();
                        })
                        .child(if is_maximized { "❐" } else { "□" }),
                )
                .child(
                    // Close (routed through close-intercept handler)
                    div()
                        .id("titlebar-close-btn")
                        .w(px(36.0))
                        .h(px(28.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_sm()
                        .text_color(theme::text_secondary())
                        .hover(|h| {
                            h.bg(theme::danger_red())
                                .text_color(theme::text_on_accent())
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |view, _event, window, cx| {
                                (on_request_close)(view, window, cx);
                            }),
                        )
                        .child("✕"),
                ),
        )
}
