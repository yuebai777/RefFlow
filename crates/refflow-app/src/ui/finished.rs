use gpui::prelude::FluentBuilder;
use gpui::{
    Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use refflow_core::{INFINITE_DURATION_SECS, format_duration_human};

use crate::app_state::{ActiveModal, RefFlowApp};
use crate::ui::theme;
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

/// Renders the M7.3 Practice Finished Summary screen centered on the Dark Zinc backdrop.
///
/// Displays actual active elapsed time (strictly excluding pause & break intervals — Bug #6 fix)
/// cleanly separated from planned total duration, plus an optional per-stage breakdown for class mode.
pub fn render_finished(
    app: &mut RefFlowApp,
    _window: &mut Window,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let summary = &app.finished_summary;
    let completed_label = format!("{} / {}", summary.completed_count, summary.total_queued);
    let actual_label = format_duration_human(summary.actual_elapsed_secs);
    let planned_label = if summary.planned_total_secs == 0 {
        "∞ / 自由计时".to_string()
    } else {
        format_duration_human(summary.planned_total_secs)
    };

    let stage_section = (summary.is_class_mode && !summary.stage_breakdown.is_empty())
        .then(|| render_stage_breakdown(&summary.stage_breakdown));

    let header = div()
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap(theme::SPACE_3)
        .child(
            div()
                .w(px(56.0))
                .h(px(56.0))
                .rounded(theme::RADIUS_PILL)
                .flex()
                .items_center()
                .justify_center()
                .bg(theme::accent_green_soft())
                .border_1()
                .border_color(theme::border_green())
                .text_2xl()
                .font_weight(FontWeight::BOLD)
                .text_color(theme::accent_green())
                .child("✓"),
        )
        .child(widgets::badge(
            "练习完成",
            theme::accent_green(),
            theme::accent_green_soft(),
            Some(theme::border_green()),
        ))
        .child(
            div()
                .text_2xl()
                .font_weight(FontWeight::BOLD)
                .text_color(theme::text_primary())
                .text_center()
                .child("干得漂亮，又完成了一组训练！"),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme::text_secondary())
                .text_center()
                .child("实际有效用时已自动剔除暂停与课间休息时间，不与计划时长重复累计。"),
        );

    let kpi_row = div()
        .w_full()
        .flex()
        .flex_row()
        .gap(theme::SPACE_3)
        .child(
            widgets::kpi_card("完成张数", completed_label, theme::accent_green())
                .flex_1()
                .min_w(px(0.0))
                .bg(theme::bg_app()),
        )
        .child(
            widgets::kpi_card("实际有效用时", actual_label, theme::accent_blue())
                .flex_1()
                .min_w(px(0.0))
                .bg(theme::bg_app()),
        )
        .child(
            widgets::kpi_card("计划总用时", planned_label, theme::accent_purple())
                .flex_1()
                .min_w(px(0.0))
                .bg(theme::bg_app()),
        );

    let actions = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(theme::SPACE_3)
        .child(
            widgets::button(
                "finished-view-stats-btn",
                "查看练习统计",
                ButtonVariant::Secondary,
                ButtonSize::Lg,
            )
            .on_click(cx.listener(|app, _event, _window, cx| {
                app.open_modal(ActiveModal::StatsManager, cx);
            })),
        )
        .child(
            widgets::button(
                "finished-return-setup-btn",
                "返回主菜单",
                ButtonVariant::Primary,
                ButtonSize::Lg,
            )
            .on_click(cx.listener(|app, _event, window, cx| {
                app.stop_session_to_setup(window, cx);
            })),
        );

    let summary_card = div()
        .w_full()
        .max_w(px(780.0))
        .flex()
        .flex_col()
        .gap(theme::SPACE_6)
        .p(theme::SPACE_6)
        .rounded(theme::RADIUS_XL)
        .bg(theme::bg_surface())
        .border_1()
        .border_color(theme::border_subtle())
        .shadow_2xl()
        .overflow_hidden()
        .child(header)
        .child(kpi_row)
        .when_some(stage_section, |el, section| el.child(section))
        .child(widgets::divider_h())
        .child(actions);

    div()
        .w_full()
        .flex_1()
        .min_h(px(0.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .p(theme::SPACE_6)
        .bg(theme::bg_app())
        .overflow_hidden()
        .child(summary_card)
}

fn render_stage_breakdown(stage_breakdown: &[(usize, usize, usize, u32)]) -> impl IntoElement {
    let stage_count = stage_breakdown.len();

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(theme::SPACE_3)
        .p(theme::SPACE_4)
        .rounded(theme::RADIUS_XL)
        .bg(theme::bg_app())
        .border_1()
        .border_color(theme::border_subtle())
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(theme::SPACE_2)
                .child(widgets::section_label("课堂阶段完成情况"))
                .child(widgets::badge(
                    format!("共 {stage_count} 阶段"),
                    theme::accent_purple(),
                    theme::accent_purple_soft(),
                    Some(theme::border_purple()),
                )),
        )
        .child(
            div()
                .id("finished-stage-breakdown")
                .w_full()
                .min_h(px(0.0))
                .max_h(px(220.0))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(theme::SPACE_3)
                .children(stage_breakdown.iter().copied().map(
                    |(stage_num, done, total, dur_secs)| {
                        render_stage_row(stage_num, done, total, dur_secs)
                    },
                )),
        )
}

fn render_stage_row(
    stage_num: usize,
    done: usize,
    total: usize,
    dur_secs: u32,
) -> impl IntoElement {
    let is_complete = total > 0 && done >= total;
    let ratio = if total > 0 {
        done as f32 / total as f32
    } else {
        0.0
    };
    let duration_label = if dur_secs >= INFINITE_DURATION_SECS {
        "∞".to_string()
    } else {
        format!("{dur_secs}秒/张")
    };
    let count_color = if is_complete {
        theme::accent_green()
    } else {
        theme::text_secondary()
    };
    let bar_color = if is_complete {
        theme::accent_green()
    } else {
        theme::accent_blue()
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(theme::SPACE_2)
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(theme::SPACE_2)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(theme::SPACE_2)
                        .min_w(px(0.0))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::text_primary())
                                .whitespace_nowrap()
                                .child(format!("阶段 {stage_num}")),
                        )
                        .child(widgets::badge(
                            duration_label,
                            theme::accent_purple(),
                            theme::accent_purple_soft(),
                            Some(theme::border_purple()),
                        )),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(count_color)
                        .whitespace_nowrap()
                        .child(format!("{done} / {total}")),
                ),
        )
        .child(widgets::progress_bar(ratio, bar_color, px(6.0)))
}
