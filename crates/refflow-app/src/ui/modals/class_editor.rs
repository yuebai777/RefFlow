use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
use refflow_core::{
    DEFAULT_BREAK_DURATION_SECS, MAX_BREAK_DURATION_SECS, MIN_BREAK_DURATION_SECS,
    estimated_total_seconds, format_duration_human,
};

use crate::app_state::{ActiveModal, BrowserViewMode, RefFlowApp, TextInputTarget};
use crate::ui::theme;
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

const DURATION_QUICK_PRESETS: &[(u32, &str)] = &[
    (30, "30s"),
    (60, "60s"),
    (120, "2m"),
    (300, "5m"),
    (600, "10m"),
];
const MAX_STAGE_COUNT: u32 = 999;

/// Renders the Class Mode Stage Editor modal (Bug #2 fix: explicit `"秒"` units everywhere).
pub fn render_class_editor(
    app: &mut RefFlowApp,
    _window: &mut Window,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let stage_snapshots: Vec<(u32, u32, usize)> = app
        .data
        .class_stages
        .iter()
        .map(|s| (s.duration, s.count, s.stage_files.len()))
        .collect();
    let stage_len = stage_snapshots.len();
    let total_images: usize = stage_snapshots.iter().map(|(_, c, _)| *c as usize).sum();
    let total_secs = estimated_total_seconds(&app.data.class_stages);
    let total_label = format_duration_human(total_secs);

    let enable_stage_alert = app.data.settings.enable_stage_alert;
    let auto_continue = app.data.settings.auto_continue;
    let break_duration = app.data.settings.break_duration;
    let active_text_focus = app.text_focus.clone();
    let text_draft = app.text_draft.clone();

    let mut stage_list = div().w_full().flex().flex_col().gap(theme::SPACE_3);
    if stage_snapshots.is_empty() {
        stage_list = stage_list.child(widgets::empty_state(
            "⏱",
            "暂无课堂阶段",
            "点击下方「新增阶段」添加第一个练习阶段。",
        ));
    } else {
        for (idx, (duration, count, stage_files_len)) in stage_snapshots.into_iter().enumerate() {
            let is_editing_dur = active_text_focus == Some(TextInputTarget::StageDuration(idx));
            let is_editing_cnt = active_text_focus == Some(TextInputTarget::StageCount(idx));
            stage_list = stage_list.child(render_stage_card(
                idx,
                stage_len,
                duration,
                count,
                stage_files_len,
                is_editing_dur,
                is_editing_cnt,
                &text_draft,
                cx,
            ));
        }
    }

    let is_editing_break = active_text_focus == Some(TextInputTarget::BreakSecs);
    let config_card = render_break_config_card(
        enable_stage_alert,
        auto_continue,
        break_duration,
        is_editing_break,
        &text_draft,
        cx,
    );

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(theme::SPACE_4)
        .child(stage_list)
        .child(config_card);

    let close_btn = widgets::button(
        "class-editor-close",
        "✕",
        ButtonVariant::Ghost,
        ButtonSize::Sm,
    )
    .on_click(cx.listener(|app, _ev, _window, cx| {
        app.commit_text_input(cx);
        app.close_modal(cx);
    }));

    let footer: AnyElement = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(theme::SPACE_3)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(theme::SPACE_2)
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text_primary())
                        .child(format!("预计总时长: {total_label}")),
                )
                .child(widgets::badge(
                    format!("{stage_len} 个阶段 · {total_images} 张"),
                    theme::text_secondary(),
                    theme::bg_control(),
                    Some(theme::border_subtle()),
                )),
        )
        .child(
            widgets::button(
                "class-editor-done",
                "完成",
                ButtonVariant::Primary,
                ButtonSize::Md,
            )
            .on_click(cx.listener(|app, _ev, _window, cx| {
                app.commit_text_input(cx);
                app.close_modal(cx);
            })),
        )
        .into_any_element();

    widgets::modal_shell(
        "modal-class-editor",
        px(900.0),
        px(760.0),
        "课堂阶段编辑器",
        Some(SharedString::from(
            "配置每个阶段的时长（统一以秒为单位）、练习张数及专属参考图来源",
        )),
        close_btn,
        body,
        Some(footer),
    )
}

#[allow(clippy::too_many_arguments)]
fn render_stage_card(
    idx: usize,
    total_stages: usize,
    duration: u32,
    count: u32,
    stage_files_len: usize,
    is_editing_dur: bool,
    is_editing_cnt: bool,
    text_draft: &str,
    cx: &mut Context<RefFlowApp>,
) -> AnyElement {
    let stage_total_secs = u64::from(duration).saturating_mul(u64::from(count));
    let stage_total_label = format_duration_human(stage_total_secs);
    let can_delete = total_stages > 1;

    let source_badge = if stage_files_len == 0 {
        widgets::badge(
            "使用全局库",
            theme::text_secondary(),
            theme::bg_control(),
            Some(theme::border_subtle()),
        )
    } else {
        widgets::badge(
            format!("专属素材 ({stage_files_len} 张)"),
            theme::accent_green(),
            theme::accent_green_soft(),
            Some(theme::border_green()),
        )
    };

    let delete_btn = widgets::button(
        ("stage-delete", idx),
        "删除",
        if can_delete {
            ButtonVariant::Danger
        } else {
            ButtonVariant::Secondary
        },
        ButtonSize::Xs,
    )
    .when(!can_delete, |el| el.opacity(0.45).cursor_default())
    .when(can_delete, |el| {
        el.on_click(cx.listener(move |app, _ev, _window, cx| {
            app.text_focus = None;
            app.text_draft.clear();
            app.remove_class_stage(idx, cx);
        }))
    });

    let header_row = div()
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
                .child(widgets::badge(
                    format!("阶段 {}", idx + 1),
                    theme::accent_blue(),
                    theme::accent_blue_soft(),
                    Some(theme::border_blue()),
                ))
                .child(source_badge)
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child(format!("{duration}秒 × {count}张 = {stage_total_label}")),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(theme::SPACE_2)
                .child(
                    widgets::button(
                        ("stage-manage-files", idx),
                        "管理专属素材",
                        ButtonVariant::Secondary,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(move |app, _ev, _window, cx| {
                        app.commit_text_input(cx);
                        app.stage_ui.view_mode = BrowserViewMode::Flat;
                        app.stage_ui.current_folder = None;
                        app.stage_ui.page = 0;
                        app.stage_ui.selected_ids.clear();
                        app.stage_ui.drag_source_idx = None;
                        app.open_modal(ActiveModal::StageFiles(idx), cx);
                    })),
                )
                .child(
                    widgets::button(
                        ("stage-pick-global", idx),
                        "从全局库挑选",
                        ButtonVariant::Purple,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(move |app, _ev, _window, cx| {
                        app.commit_text_input(cx);
                        app.stage_ui.view_mode = BrowserViewMode::Flat;
                        app.stage_ui.current_folder = None;
                        app.stage_ui.page = 0;
                        app.stage_ui.selected_ids.clear();
                        app.stage_ui.drag_source_idx = None;
                        app.open_modal(ActiveModal::StagePicker(idx), cx);
                    })),
                )
                .child(delete_btn),
        );

    let dur_input = render_numeric_pill(
        ("stage-dur-input", idx),
        duration,
        "秒",
        is_editing_dur,
        text_draft,
        TextInputTarget::StageDuration(idx),
        cx,
    );

    let dur_hint = (duration >= 60).then(|| {
        div()
            .text_xs()
            .text_color(theme::accent_amber())
            .child(format!("({})", format_duration_human(u64::from(duration))))
    });

    let mut quick_pills = div()
        .flex()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(theme::SPACE_1);
    for &(preset_secs, preset_label) in DURATION_QUICK_PRESETS {
        let is_active = duration == preset_secs;
        quick_pills = quick_pills.child(
            widgets::button(
                format!("stage-dur-preset-{idx}-{preset_secs}"),
                preset_label,
                if is_active {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                },
                ButtonSize::Xs,
            )
            .on_click(cx.listener(move |app, _ev, _window, cx| {
                set_stage_duration(app, idx, preset_secs, cx);
            })),
        );
    }

    let duration_row = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .flex_wrap()
        .gap(theme::SPACE_2)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(theme::SPACE_1)
                .child(
                    div()
                        .w(px(56.0))
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::text_secondary())
                        .child("单张时长"),
                )
                .child(
                    widgets::button(
                        ("stage-dur-m15", idx),
                        "-15",
                        ButtonVariant::Secondary,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(move |app, _ev, _window, cx| {
                        adjust_stage_duration(app, idx, -15, cx);
                    })),
                )
                .child(
                    widgets::button(
                        ("stage-dur-m5", idx),
                        "-5",
                        ButtonVariant::Secondary,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(move |app, _ev, _window, cx| {
                        adjust_stage_duration(app, idx, -5, cx);
                    })),
                )
                .child(dur_input)
                .when_some(dur_hint, |el, hint| el.child(hint))
                .child(
                    widgets::button(
                        ("stage-dur-p5", idx),
                        "+5",
                        ButtonVariant::Secondary,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(move |app, _ev, _window, cx| {
                        adjust_stage_duration(app, idx, 5, cx);
                    })),
                )
                .child(
                    widgets::button(
                        ("stage-dur-p15", idx),
                        "+15",
                        ButtonVariant::Secondary,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(move |app, _ev, _window, cx| {
                        adjust_stage_duration(app, idx, 15, cx);
                    })),
                ),
        )
        .child(quick_pills);

    let count_input = render_numeric_pill(
        ("stage-cnt-input", idx),
        count,
        "张",
        is_editing_cnt,
        text_draft,
        TextInputTarget::StageCount(idx),
        cx,
    );

    let count_row = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(theme::SPACE_1)
        .child(
            div()
                .w(px(56.0))
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::text_secondary())
                .child("练习张数"),
        )
        .child(
            widgets::button(
                ("stage-cnt-m1", idx),
                "-1",
                ButtonVariant::Secondary,
                ButtonSize::Xs,
            )
            .when(count <= 1, |el| el.opacity(0.45).cursor_default())
            .when(count > 1, |el| {
                el.on_click(cx.listener(move |app, _ev, _window, cx| {
                    adjust_stage_count(app, idx, -1, cx);
                }))
            }),
        )
        .child(count_input)
        .child(
            widgets::button(
                ("stage-cnt-p1", idx),
                "+1",
                ButtonVariant::Secondary,
                ButtonSize::Xs,
            )
            .on_click(cx.listener(move |app, _ev, _window, cx| {
                adjust_stage_count(app, idx, 1, cx);
            })),
        )
        .when(is_editing_dur || is_editing_cnt, |el| {
            el.child(
                div()
                    .ml(theme::SPACE_2)
                    .text_xs()
                    .text_color(theme::accent_blue())
                    .child("输入数字后按 Enter 确认，Esc 取消"),
            )
        });

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(theme::SPACE_3)
        .p(theme::SPACE_4)
        .rounded(theme::RADIUS_XL)
        .bg(theme::bg_elevated())
        .border_1()
        .border_color(theme::border_subtle())
        .child(header_row)
        .child(widgets::divider_h())
        .child(duration_row)
        .child(count_row)
        .into_any_element()
}

fn render_break_config_card(
    enable_stage_alert: bool,
    auto_continue: bool,
    break_duration: u32,
    is_editing_break: bool,
    text_draft: &str,
    cx: &mut Context<RefFlowApp>,
) -> AnyElement {
    let clamped_break = break_duration.clamp(MIN_BREAK_DURATION_SECS, MAX_BREAK_DURATION_SECS);
    let break_input = render_numeric_pill(
        "class-break-secs-input",
        clamped_break,
        "秒",
        is_editing_break,
        text_draft,
        TextInputTarget::BreakSecs,
        cx,
    );

    let add_stage_btn = widgets::button(
        "class-add-stage-btn",
        "+ 新增阶段",
        ButtonVariant::Success,
        ButtonSize::Md,
    )
    .on_click(cx.listener(|app, _ev, _window, cx| {
        app.commit_text_input(cx);
        app.add_class_stage(cx);
    }));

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
        .child(widgets::section_label("阶段衔接与休息配置"))
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .flex_wrap()
                .gap(theme::SPACE_3)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(theme::SPACE_2)
                        .child(
                            widgets::toggle_switch("class-toggle-break-alert", enable_stage_alert)
                                .on_click(cx.listener(|app, _ev, _window, cx| {
                                    app.toggle_stage_break_alert(cx);
                                })),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme::text_primary())
                                .child("阶段切换休息提示"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(theme::SPACE_2)
                        .child(
                            widgets::toggle_switch("class-toggle-auto-continue", auto_continue)
                                .on_click(cx.listener(|app, _ev, _window, cx| {
                                    app.toggle_stage_auto_continue(cx);
                                })),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme::text_primary())
                                .child("自动倒计时进入下一阶段"),
                        ),
                ),
        )
        .child(widgets::divider_h())
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .flex_wrap()
                .gap(theme::SPACE_3)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(theme::SPACE_1)
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme::text_secondary())
                                .mr(theme::SPACE_1)
                                .child("休息倒计时"),
                        )
                        .child(
                            widgets::button(
                                "class-break-m5",
                                "-5",
                                ButtonVariant::Secondary,
                                ButtonSize::Xs,
                            )
                            .on_click(cx.listener(
                                |app, _ev, _window, cx| {
                                    adjust_break_duration(app, -5, cx);
                                },
                            )),
                        )
                        .child(
                            widgets::button(
                                "class-break-m1",
                                "-1",
                                ButtonVariant::Secondary,
                                ButtonSize::Xs,
                            )
                            .on_click(cx.listener(
                                |app, _ev, _window, cx| {
                                    adjust_break_duration(app, -1, cx);
                                },
                            )),
                        )
                        .child(break_input)
                        .child(
                            widgets::button(
                                "class-break-p1",
                                "+1",
                                ButtonVariant::Secondary,
                                ButtonSize::Xs,
                            )
                            .on_click(cx.listener(
                                |app, _ev, _window, cx| {
                                    adjust_break_duration(app, 1, cx);
                                },
                            )),
                        )
                        .child(
                            widgets::button(
                                "class-break-p5",
                                "+5",
                                ButtonVariant::Secondary,
                                ButtonSize::Xs,
                            )
                            .on_click(cx.listener(
                                |app, _ev, _window, cx| {
                                    adjust_break_duration(app, 5, cx);
                                },
                            )),
                        )
                        .child(
                            div()
                                .ml(theme::SPACE_1)
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child(format!(
                                    "({MIN_BREAK_DURATION_SECS}–{MAX_BREAK_DURATION_SECS} 秒)"
                                )),
                        ),
                )
                .child(add_stage_btn),
        )
        .into_any_element()
}

fn render_numeric_pill(
    id: impl Into<ElementId>,
    value: u32,
    unit: &'static str,
    is_editing: bool,
    text_draft: &str,
    target: TextInputTarget,
    cx: &mut Context<RefFlowApp>,
) -> AnyElement {
    let display = if is_editing {
        format!("{text_draft}|")
    } else {
        value.to_string()
    };

    div()
        .id(id)
        .h(px(28.0))
        .min_w(px(74.0))
        .px(theme::SPACE_2)
        .rounded(theme::RADIUS_MD)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(theme::SPACE_1)
        .cursor_pointer()
        .border_1()
        .when(is_editing, |el| {
            el.bg(theme::accent_blue_soft())
                .border_color(theme::accent_blue())
        })
        .when(!is_editing, |el| {
            el.bg(theme::bg_app())
                .border_color(theme::border_strong())
                .hover(|h| h.border_color(theme::border_blue()))
        })
        .on_click(cx.listener(move |app, _ev, _window, cx| {
            if app.text_focus.as_ref() == Some(&target) {
                app.commit_text_input(cx);
                return;
            }
            if app.text_focus.is_some() {
                app.commit_text_input(cx);
            }
            let current = match &target {
                TextInputTarget::StageDuration(i) => {
                    app.data.class_stages.get(*i).map_or(value, |s| s.duration)
                }
                TextInputTarget::StageCount(i) => {
                    app.data.class_stages.get(*i).map_or(value, |s| s.count)
                }
                TextInputTarget::BreakSecs => app.data.settings.break_duration,
                _ => value,
            };
            app.begin_text_input(target.clone(), current.to_string(), cx);
        }))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::text_primary())
                .child(display),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::text_secondary())
                .child(unit),
        )
        .into_any_element()
}

fn set_stage_duration(app: &mut RefFlowApp, idx: usize, secs: u32, cx: &mut Context<RefFlowApp>) {
    if app.text_focus == Some(TextInputTarget::StageDuration(idx)) {
        app.text_focus = None;
        app.text_draft.clear();
    } else if app.text_focus.is_some() {
        app.commit_text_input(cx);
    }
    if let Some(st) = app.data.class_stages.get_mut(idx) {
        st.duration = secs.max(1);
        app.schedule_data_save(cx);
        cx.notify();
    }
}

fn adjust_stage_duration(
    app: &mut RefFlowApp,
    idx: usize,
    delta: i32,
    cx: &mut Context<RefFlowApp>,
) {
    if app.text_focus.is_some() {
        app.commit_text_input(cx);
    }
    if let Some(st) = app.data.class_stages.get_mut(idx) {
        let next = i64::from(st.duration) + i64::from(delta);
        st.duration = u32::try_from(next.max(1)).unwrap_or(u32::MAX);
        app.schedule_data_save(cx);
        cx.notify();
    }
}

fn adjust_stage_count(app: &mut RefFlowApp, idx: usize, delta: i32, cx: &mut Context<RefFlowApp>) {
    if app.text_focus.is_some() {
        app.commit_text_input(cx);
    }
    if let Some(st) = app.data.class_stages.get_mut(idx) {
        let next = (i64::from(st.count) + i64::from(delta)).clamp(1, i64::from(MAX_STAGE_COUNT));
        st.count = u32::try_from(next).unwrap_or(1);
        app.schedule_data_save(cx);
        cx.notify();
    }
}

fn adjust_break_duration(app: &mut RefFlowApp, delta: i32, cx: &mut Context<RefFlowApp>) {
    if app.text_focus.is_some() {
        app.commit_text_input(cx);
    }
    let next = (i64::from(app.data.settings.break_duration) + i64::from(delta)).clamp(
        i64::from(MIN_BREAK_DURATION_SECS),
        i64::from(MAX_BREAK_DURATION_SECS),
    );
    let secs = u32::try_from(next).unwrap_or(DEFAULT_BREAK_DURATION_SECS);
    app.set_break_duration(secs, cx);
}
