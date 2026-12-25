#![allow(dead_code)]

use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Div, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    Pixels, SharedString, Stateful, StatefulInteractiveElement, Styled, div, px, relative, rgba,
};

use crate::ui::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Success,
    Purple,
    Warning,
    Danger,
    Ghost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonSize {
    Xs,
    Sm,
    Md,
    Lg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

/// Dark Zinc card container (`#18181b`, 1px `#27272a` border, 12px radius, 16px padding).
pub fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .p(theme::SPACE_4)
        .rounded(theme::RADIUS_XL)
        .bg(theme::bg_surface())
        .border_1()
        .border_color(theme::border_subtle())
}

/// Styled clickable Dark Zinc button; callers chain `.on_click(...)` or `.on_mouse_down(...)`.
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    variant: ButtonVariant,
    size: ButtonSize,
) -> Stateful<Div> {
    let (bg, fg, border, hover_bg, hover_fg): (Hsla, Hsla, Option<Hsla>, Hsla, Hsla) = match variant
    {
        ButtonVariant::Primary => (
            theme::accent_blue(),
            theme::text_on_accent(),
            None,
            theme::accent_blue_hover(),
            theme::text_on_accent(),
        ),
        ButtonVariant::Secondary => (
            theme::bg_control(),
            theme::text_primary(),
            Some(theme::border_strong()),
            theme::bg_control_hover(),
            theme::text_primary(),
        ),
        ButtonVariant::Success => (
            theme::accent_green_soft(),
            theme::accent_green(),
            Some(theme::border_green()),
            rgba(0x22c55e38).into(),
            theme::accent_green(),
        ),
        ButtonVariant::Purple => (
            theme::accent_purple_soft(),
            theme::accent_purple(),
            Some(theme::border_purple()),
            rgba(0xa855f738).into(),
            theme::accent_purple(),
        ),
        ButtonVariant::Warning => (
            theme::accent_amber_soft(),
            theme::accent_amber(),
            Some(theme::border_amber()),
            rgba(0xf59e0b38).into(),
            theme::accent_amber(),
        ),
        ButtonVariant::Danger => (
            theme::danger_red(),
            theme::text_on_accent(),
            None,
            theme::danger_red_hover(),
            theme::text_on_accent(),
        ),
        ButtonVariant::Ghost => (
            rgba(0x00000000).into(),
            theme::text_secondary(),
            None,
            theme::bg_control(),
            theme::text_primary(),
        ),
    };

    let base = div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .whitespace_nowrap()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .bg(bg)
        .text_color(fg)
        .when_some(border, |el, color| el.border_1().border_color(color))
        .hover(move |h| h.bg(hover_bg).text_color(hover_fg))
        .active(|a| a.opacity(0.85));

    let sized = match size {
        ButtonSize::Xs => base
            .h(px(24.0))
            .px(px(8.0))
            .gap(theme::SPACE_1)
            .rounded(theme::RADIUS_SM)
            .text_xs(),
        ButtonSize::Sm => base
            .h(px(28.0))
            .px(px(10.0))
            .gap(px(6.0))
            .rounded(theme::RADIUS_MD)
            .text_xs(),
        ButtonSize::Md => base
            .h(px(34.0))
            .px(px(14.0))
            .gap(px(6.0))
            .rounded(theme::RADIUS_LG)
            .text_sm(),
        ButtonSize::Lg => base
            .h(px(42.0))
            .px(theme::SPACE_5)
            .gap(theme::SPACE_2)
            .rounded(theme::RADIUS_LG)
            .text_base(),
    };

    sized.child(label.into())
}

/// Compact pill badge with optional 1px border.
pub fn badge(label: impl Into<SharedString>, fg: Hsla, bg: Hsla, border: Option<Hsla>) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .whitespace_nowrap()
        .px(theme::SPACE_2)
        .py(px(2.0))
        .rounded(theme::RADIUS_PILL)
        .bg(bg)
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .when_some(border, |el, color| el.border_1().border_color(color))
        .child(label.into())
}

/// Pill toggle switch with circular thumb; blue when checked, zinc-700 (`#3f3f46`) when unchecked.
pub fn toggle_switch(id: impl Into<ElementId>, checked: bool) -> Stateful<Div> {
    let thumb = div()
        .w(px(16.0))
        .h(px(16.0))
        .rounded(theme::RADIUS_PILL)
        .bg(theme::text_on_accent())
        .shadow_sm();
    let unchecked_bg = if theme::is_dark_mode() {
        theme::bg_control_hover()
    } else {
        theme::border_strong()
    };
    let unchecked_hover: Hsla = if theme::is_dark_mode() {
        rgba(0x52525bff).into()
    } else {
        rgba(0xa1a1aaff).into()
    };

    div()
        .id(id)
        .w(px(36.0))
        .h(px(20.0))
        .p(px(2.0))
        .rounded(theme::RADIUS_PILL)
        .flex()
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .cursor_pointer()
        .when(checked, |el| {
            el.justify_end()
                .bg(theme::accent_blue())
                .hover(|h| h.bg(theme::accent_blue_hover()))
        })
        .when(!checked, |el| {
            el.justify_start()
                .bg(unchecked_bg)
                .hover(move |h| h.bg(unchecked_hover))
        })
        .active(|a| a.opacity(0.85))
        .child(thumb)
}

/// 16x16 crisp checkbox visual displaying `✓` when checked.
pub fn checkbox_box(checked: bool) -> Div {
    div()
        .w(px(16.0))
        .h(px(16.0))
        .rounded(theme::RADIUS_SM)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .border_1()
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .when(checked, |el| {
            el.bg(theme::accent_blue())
                .border_color(theme::accent_blue())
                .text_color(theme::text_on_accent())
                .child("✓")
        })
        .when(!checked, |el| {
            el.bg(theme::bg_app()).border_color(theme::border_strong())
        })
}

/// Muted section heading label.
pub fn section_label(text: impl Into<SharedString>) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::text_muted())
        .child(text.into())
}

/// Full-width 1px horizontal divider.
pub fn divider_h() -> Div {
    div()
        .w_full()
        .h(px(1.0))
        .flex_shrink_0()
        .bg(theme::border_subtle())
}

/// Fixed-height 1px vertical divider.
pub fn divider_v(height: Pixels) -> Div {
    div()
        .w(px(1.0))
        .h(height)
        .flex_shrink_0()
        .bg(theme::border_subtle())
}

fn modal_backdrop() -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .p(theme::SPACE_6)
        .bg(theme::bg_backdrop())
        .occlude()
}

fn modal_card(id: ElementId, max_width: Pixels) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .max_w(max_width)
        .flex()
        .flex_col()
        .bg(theme::bg_surface())
        .border_1()
        .border_color(theme::border_subtle())
        .rounded(theme::RADIUS_XL)
        .shadow_2xl()
        .overflow_hidden()
        .occlude()
}

/// Full-screen dimmed modal backdrop centering a Dark Zinc card; occludes mouse input behind it.
pub fn modal_overlay(
    id: impl Into<ElementId>,
    max_width: Pixels,
    content: impl IntoElement,
) -> Div {
    modal_backdrop().child(modal_card(id.into(), max_width).child(content))
}

/// Structured modal dialog with header (title, optional subtitle, caller-wired close button),
/// scrollable body, and optional footer action bar.
#[allow(clippy::too_many_arguments)]
pub fn modal_shell(
    id: impl Into<ElementId>,
    max_width: Pixels,
    max_height: Pixels,
    title: impl Into<SharedString>,
    subtitle: Option<SharedString>,
    close_btn: impl IntoElement,
    body: impl IntoElement,
    footer: Option<AnyElement>,
) -> Div {
    let id = id.into();
    let body_id = ElementId::NamedChild(Arc::new(id.clone()), SharedString::from("body"));

    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(theme::SPACE_3)
        .px(theme::SPACE_5)
        .py(theme::SPACE_4)
        .border_b_1()
        .border_color(theme::border_subtle())
        .flex_shrink_0()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .min_w(px(0.0))
                .flex_1()
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text_primary())
                        .truncate()
                        .child(title.into()),
                )
                .when_some(subtitle, |el, sub| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(theme::text_secondary())
                            .truncate()
                            .child(sub),
                    )
                }),
        )
        .child(close_btn);

    let scroll_body = div()
        .id(body_id)
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .px(theme::SPACE_5)
        .py(theme::SPACE_4)
        .child(body);

    let card = modal_card(id, max_width)
        .max_h(max_height)
        .child(header)
        .child(scroll_body)
        .when_some(footer, |el, f| {
            el.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap(theme::SPACE_2)
                    .px(theme::SPACE_5)
                    .py(theme::SPACE_3)
                    .border_t_1()
                    .border_color(theme::border_subtle())
                    .bg(theme::bg_elevated())
                    .flex_shrink_0()
                    .child(f),
            )
        });

    modal_backdrop().child(card)
}

/// Floating Dark Zinc notification banner with semantic accent indicator.
pub fn toast_banner(message: impl Into<SharedString>, kind: ToastKind) -> Div {
    let (accent, border, fg) = match kind {
        ToastKind::Info => (
            theme::accent_blue(),
            theme::border_blue(),
            theme::text_primary(),
        ),
        ToastKind::Success => (
            theme::accent_green(),
            theme::border_green(),
            theme::accent_green(),
        ),
        ToastKind::Warning => (
            theme::accent_amber(),
            theme::border_amber(),
            theme::accent_amber(),
        ),
        ToastKind::Error => (
            theme::danger_red(),
            theme::border_red(),
            theme::text_primary(),
        ),
    };

    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(theme::SPACE_2)
        .px(theme::SPACE_3)
        .py(theme::SPACE_2)
        .rounded(theme::RADIUS_LG)
        .bg(theme::bg_elevated())
        .border_1()
        .border_color(border)
        .shadow_lg()
        .child(
            div()
                .w(px(8.0))
                .h(px(8.0))
                .rounded(theme::RADIUS_PILL)
                .flex_shrink_0()
                .bg(accent),
        )
        .child(div().text_sm().text_color(fg).child(message.into()))
}

/// Centered empty-state panel with icon glyph, title, and muted helper hint.
pub fn empty_state(
    icon: impl Into<SharedString>,
    title: impl Into<SharedString>,
    hint: impl Into<SharedString>,
) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(theme::SPACE_2)
        .py(theme::SPACE_6)
        .px(theme::SPACE_4)
        .rounded(theme::RADIUS_LG)
        .bg(theme::bg_app())
        .border_1()
        .border_color(theme::border_subtle())
        .child(
            div()
                .w(px(40.0))
                .h(px(40.0))
                .rounded(theme::RADIUS_PILL)
                .flex()
                .items_center()
                .justify_center()
                .bg(theme::bg_surface())
                .border_1()
                .border_color(theme::border_subtle())
                .text_lg()
                .text_color(theme::text_muted())
                .child(icon.into()),
        )
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::text_secondary())
                .text_center()
                .child(title.into()),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme::text_muted())
                .text_center()
                .child(hint.into()),
        )
}

/// Horizontal progress bar with ratio safely clamped to `0.0..=1.0`.
pub fn progress_bar(ratio: f32, fill: Hsla, height: Pixels) -> Div {
    let clamped = if ratio.is_finite() {
        ratio.clamp(0.0, 1.0)
    } else {
        0.0
    };

    div()
        .w_full()
        .h(height)
        .rounded(theme::RADIUS_PILL)
        .bg(theme::bg_control())
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(relative(clamped))
                .rounded(theme::RADIUS_PILL)
                .bg(fill),
        )
}

/// Compact KPI metric card displaying a muted label and accented large value.
pub fn kpi_card(
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    accent: Hsla,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(theme::SPACE_1)
        .p(theme::SPACE_4)
        .rounded(theme::RADIUS_XL)
        .bg(theme::bg_surface())
        .border_1()
        .border_color(theme::border_subtle())
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::text_muted())
                .child(label.into()),
        )
        .child(
            div()
                .text_2xl()
                .font_weight(FontWeight::BOLD)
                .text_color(accent)
                .child(value.into()),
        )
}
