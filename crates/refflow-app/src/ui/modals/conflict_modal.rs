use gpui::prelude::FluentBuilder;
use gpui::{
    Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use refflow_core::find_drawn_indices;

use crate::app_state::RefFlowApp;
use crate::ui::theme;
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

/// Renders the drawn-history conflict confirmation dialog (Bug #1 fix).
pub fn render_conflict_modal(
    app: &mut RefFlowApp,
    window: &mut Window,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let (total_count, drawn_count) = match app.pending_session_queue.as_deref() {
        Some(queue) => (
            queue.len(),
            find_drawn_indices(queue, app.active_history()).len(),
        ),
        None => (0, 0),
    };
    let all_drawn = total_count > 0 && drawn_count == total_count;

    let viewport_h = f32::from(window.viewport_size().height);
    let max_height = px((viewport_h - 48.0).clamp(240.0, 520.0));

    let close_btn = widgets::button(
        "conflict-close-btn",
        "✕",
        ButtonVariant::Ghost,
        ButtonSize::Xs,
    )
    .on_click(cx.listener(|app, _, _, cx| {
        app.pending_session_queue = None;
        app.close_modal(cx);
    }));

    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(theme::SPACE_3)
        .px(theme::SPACE_5)
        .py(theme::SPACE_4)
        .border_b_1()
        .border_color(theme::border_amber())
        .bg(theme::accent_amber_soft())
        .flex_shrink_0()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(theme::SPACE_3)
                .min_w(px(0.0))
                .flex_1()
                .child(
                    div()
                        .w(px(28.0))
                        .h(px(28.0))
                        .rounded(theme::RADIUS_PILL)
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .bg(theme::accent_amber_soft())
                        .border_1()
                        .border_color(theme::border_amber())
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::accent_amber())
                        .child("!"),
                )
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
                                .child("检测到已画参考图"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::accent_amber())
                                .truncate()
                                .child("开始前请确认如何处理历史冲突"),
                        ),
                ),
        )
        .child(close_btn);

    let body = div()
        .id("conflict-modal-body")
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(theme::SPACE_3)
        .px(theme::SPACE_5)
        .py(theme::SPACE_4)
        .child(
            div()
                .text_sm()
                .text_color(theme::text_primary())
                .whitespace_normal()
                .child(format!(
                    "本次生成的队列共 {total_count} 张，其中包含 {drawn_count} 张已画过的参考图。请选择如何开始："
                )),
        )
        .when(all_drawn, |el| {
            el.child(
                div()
                    .w_full()
                    .px(theme::SPACE_3)
                    .py(theme::SPACE_2)
                    .rounded(theme::RADIUS_LG)
                    .bg(theme::accent_amber_soft())
                    .border_1()
                    .border_color(theme::border_amber())
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::accent_amber())
                    .whitespace_normal()
                    .child("注意：全部图片均已画过，若选择「排除已画」将导致队列为空。"),
            )
        });

    let footer = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(theme::SPACE_2)
        .px(theme::SPACE_5)
        .py(theme::SPACE_3)
        .border_t_1()
        .border_color(theme::border_subtle())
        .bg(theme::bg_elevated())
        .flex_shrink_0()
        .child(
            widgets::button(
                "conflict-cancel-btn",
                "取消",
                ButtonVariant::Ghost,
                ButtonSize::Md,
            )
            .on_click(cx.listener(|app, _, _, cx| {
                app.pending_session_queue = None;
                app.close_modal(cx);
            })),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(theme::SPACE_2)
                .child(
                    widgets::button(
                        "conflict-exclude-btn",
                        "排除已画并开始",
                        ButtonVariant::Success,
                        ButtonSize::Md,
                    )
                    .on_click(cx.listener(|app, _, window, cx| {
                        app.start_from_pending_queue(true, window, cx);
                    })),
                )
                .child(
                    widgets::button(
                        "conflict-include-btn",
                        "仍包含并开始",
                        ButtonVariant::Primary,
                        ButtonSize::Md,
                    )
                    .on_click(cx.listener(|app, _, window, cx| {
                        app.start_from_pending_queue(false, window, cx);
                    })),
                ),
        );

    let card = div()
        .id("conflict-confirm-modal")
        .w_full()
        .max_w(px(480.0))
        .max_h(max_height)
        .flex()
        .flex_col()
        .bg(theme::bg_surface())
        .border_1()
        .border_color(theme::border_amber())
        .rounded(theme::RADIUS_XL)
        .shadow_2xl()
        .overflow_hidden()
        .occlude()
        .child(header)
        .child(body)
        .child(footer);

    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .p(theme::SPACE_6)
        .bg(theme::bg_backdrop())
        .occlude()
        .child(card)
}
