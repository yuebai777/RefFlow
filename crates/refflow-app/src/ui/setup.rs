use std::path::PathBuf;

use gpui::prelude::FluentBuilder;
use gpui::{
    Context, ElementId, ExternalPaths, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Window, div, px, rgba,
};
use refflow_core::{FitMode, INFINITE_DURATION_SECS, PlaybackOrder};

use crate::app_state::{ActiveModal, RefFlowApp, TextInputTarget};
use crate::ui::theme;
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

const COMPACT_MIN_WIDTH: f32 = 700.0;
const COMPACT_MIN_HEIGHT: f32 = 460.0;
const LEFT_COL_RATIO: f32 = 0.36;
const LEFT_COL_MIN_WIDTH: f32 = 260.0;
const LEFT_COL_MAX_WIDTH: f32 = 340.0;

const DURATION_PRESETS: &[(u32, &str)] = &[
    (30, "30s"),
    (60, "60s"),
    (120, "2m"),
    (300, "5m"),
    (600, "10m"),
    (INFINITE_DURATION_SECS, "∞"),
];

const COUNT_PRESETS: &[(u32, &str)] = &[(0, "全部"), (5, "5"), (10, "10"), (20, "20"), (30, "30")];

/// Renders the Dark Zinc Setup cockpit (3 fixed-frame zones, zero-scroll on desktop sizes)
/// with recursive OS drag-and-drop across the entire window.
pub fn render_setup(
    app: &mut RefFlowApp,
    window: &mut Window,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let vp = window.viewport_size();
    let vw = vp.width.as_f32();
    let vh = vp.height.as_f32();
    let is_compact = vw < COMPACT_MIN_WIDTH || vh < COMPACT_MIN_HEIGHT;
    let left_col_width = (vw * LEFT_COL_RATIO).clamp(LEFT_COL_MIN_WIDTH, LEFT_COL_MAX_WIDTH);

    let can_start = if app.data.settings.is_class_mode {
        !app.data.library.is_empty()
            || app
                .data
                .class_stages
                .iter()
                .any(|stage| !stage.stage_files.is_empty())
    } else {
        !app.data.library.is_empty()
    };

    let workspace = div()
        .id("setup-workspace")
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .p(px(12.0))
        .gap(px(12.0))
        .flex()
        .when(!is_compact, |el| {
            el.flex_row()
                .items_stretch()
                .overflow_hidden()
                .child(
                    div()
                        .w(px(left_col_width))
                        .h_full()
                        .min_h(px(0.0))
                        .flex_shrink_0()
                        .child(render_library_card(app, false, cx)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .h_full()
                        .min_h(px(0.0))
                        .child(render_config_card(app, false, cx)),
                )
        })
        .when(is_compact, |el| {
            el.flex_col()
                .overflow_y_scroll()
                .child(render_library_card(app, true, cx))
                .child(render_config_card(app, true, cx))
        });

    div()
        .id("setup-root")
        .size_full()
        .min_h(px(0.0))
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(theme::bg_app())
        .drag_over::<ExternalPaths>(|style, _paths, _window, _cx| style.bg(rgba(0x3b82f60f)))
        .on_drop::<ExternalPaths>(cx.listener(|this, external: &ExternalPaths, _window, cx| {
            let paths: Vec<PathBuf> = external.paths().to_vec();
            this.import_paths(paths, None, cx);
        }))
        .child(render_toolbar(app, cx))
        .child(workspace)
        .child(render_launch_bar(app, can_start, cx))
}

/// Zone 1 — Fixed 46px single-row top toolbar.
fn render_toolbar(app: &RefFlowApp, cx: &mut Context<RefFlowApp>) -> impl IntoElement {
    let active_preset = app.active_preset();
    let is_active = active_preset.is_some();
    let preset_label = active_preset.map_or_else(
        || "默认工作区 · 切换预设".to_string(),
        |p| format!("预设 · {}", p.name),
    );
    let is_dirty = app.is_current_preset_dirty();

    let preset_pill = div()
        .id("setup-preset-pill")
        .h(px(26.0))
        .px(px(10.0))
        .min_w(px(0.0))
        .overflow_hidden()
        .rounded(theme::RADIUS_PILL)
        .border_1()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .cursor_pointer()
        .when(is_active, |el| {
            el.bg(theme::accent_purple_soft())
                .border_color(theme::border_purple())
                .text_color(theme::accent_purple())
                .hover(|h| h.bg(rgba(0xa855f738)))
        })
        .when(!is_active, |el| {
            el.bg(theme::bg_control())
                .border_color(theme::border_subtle())
                .text_color(theme::text_secondary())
                .hover(|h| {
                    h.bg(theme::bg_control_hover())
                        .border_color(theme::border_strong())
                        .text_color(theme::text_primary())
                })
        })
        .active(|a| a.opacity(0.85))
        .on_click(cx.listener(|this, _ev, _window, cx| {
            this.open_modal(ActiveModal::PresetManager, cx);
        }))
        .child(
            div()
                .min_w(px(0.0))
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .truncate()
                .child(preset_label),
        )
        .when(is_dirty, |el| {
            el.child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .pl(px(4.0))
                    .child(
                        div()
                            .w(px(6.0))
                            .h(px(6.0))
                            .rounded(theme::RADIUS_PILL)
                            .bg(theme::accent_amber()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::accent_amber())
                            .whitespace_nowrap()
                            .child("未保存"),
                    ),
            )
        });

    let left = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .min_w(px(0.0))
        .flex_1()
        .child(
            div()
                .w(px(26.0))
                .h(px(26.0))
                .rounded(theme::RADIUS_MD)
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .bg(theme::accent_blue_soft())
                .border_1()
                .border_color(theme::border_blue())
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(theme::accent_blue())
                .child("R"),
        )
        .child(
            div()
                .flex_shrink_0()
                .whitespace_nowrap()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(theme::text_primary())
                .child("RefFlow"),
        )
        .child(widgets::divider_v(px(16.0)))
        .child(preset_pill)
        .when(is_active, |el| {
            el.child(
                widgets::button(
                    "setup-save-preset-btn",
                    "保存",
                    if is_dirty {
                        ButtonVariant::Success
                    } else {
                        ButtonVariant::Secondary
                    },
                    ButtonSize::Xs,
                )
                .on_click(cx.listener(|this, _ev, _window, cx| {
                    this.save_current_preset(cx);
                })),
            )
            .child(
                widgets::button(
                    "setup-exit-preset-btn",
                    "退出",
                    ButtonVariant::Secondary,
                    ButtonSize::Xs,
                )
                .on_click(cx.listener(|this, _ev, _window, cx| {
                    this.request_exit_preset(cx);
                })),
            )
        });

    let theme_label = format!("主题 · {}", app.data.settings.theme_mode.label());

    let right = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .flex_shrink_0()
        .child(
            widgets::button(
                "setup-theme-btn",
                theme_label,
                ButtonVariant::Ghost,
                ButtonSize::Xs,
            )
            .on_click(cx.listener(|this, _ev, window, cx| {
                this.cycle_theme_mode(window, cx);
            })),
        )
        .child(
            widgets::button(
                "setup-stats-btn",
                "统计",
                ButtonVariant::Secondary,
                ButtonSize::Xs,
            )
            .on_click(cx.listener(|this, _ev, _window, cx| {
                this.open_modal(ActiveModal::StatsManager, cx);
            })),
        )
        .child(
            widgets::button(
                "setup-import-backup-btn",
                "导入备份",
                ButtonVariant::Ghost,
                ButtonSize::Xs,
            )
            .on_click(cx.listener(|this, _ev, _window, cx| {
                this.prompt_import_backup(cx);
            })),
        )
        .child(
            widgets::button(
                "setup-export-backup-btn",
                "导出备份",
                ButtonVariant::Ghost,
                ButtonSize::Xs,
            )
            .on_click(cx.listener(|this, _ev, _window, cx| {
                this.prompt_export_backup(cx);
            })),
        );

    div()
        .w_full()
        .h(px(46.0))
        .flex_shrink_0()
        .px(px(16.0))
        .bg(theme::bg_surface())
        .border_b_1()
        .border_color(theme::border_subtle())
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .child(left)
        .child(right)
}

/// Zone 2 Left Card — Unified「素材库 & 进度」.
fn render_library_card(
    app: &RefFlowApp,
    is_compact: bool,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let total_items = app.data.library.len();
    let folder_label = app.global_folder_label();
    let missing_count = app.missing_count();

    let active_history = app.active_history();
    let total_drawn = active_history.len();
    let use_global = app.active_uses_global_history();
    let drawn_in_lib = app
        .data
        .library
        .iter()
        .filter(|item| active_history.contains(&item.id))
        .count();
    let ratio = if total_items > 0 {
        drawn_in_lib as f32 / total_items as f32
    } else {
        0.0
    };
    let progress_text = if total_items > 0 {
        let pct = (ratio * 100.0).clamp(0.0, 100.0);
        format!("{drawn_in_lib}/{total_items} ({pct:.0}%)")
    } else {
        format!("{total_drawn} 条")
    };

    let header = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .flex_shrink_0()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .min_w(px(0.0))
                .flex_1()
                .child(widgets::section_label("参考素材").flex_shrink_0())
                .child(widgets::badge(
                    format!("{total_items} 张"),
                    if total_items > 0 {
                        theme::accent_blue()
                    } else {
                        theme::text_muted()
                    },
                    if total_items > 0 {
                        theme::accent_blue_soft()
                    } else {
                        theme::bg_control()
                    },
                    None,
                ))
                .child(
                    div()
                        .min_w(px(0.0))
                        .flex_1()
                        .text_xs()
                        .text_color(theme::text_muted())
                        .truncate()
                        .child(folder_label),
                ),
        )
        .when(missing_count > 0, |el| {
            el.child(
                widgets::button(
                    "setup-missing-btn",
                    format!("{missing_count} 丢失"),
                    ButtonVariant::Warning,
                    ButtonSize::Xs,
                )
                .on_click(cx.listener(|this, _ev, _window, cx| {
                    this.open_modal(ActiveModal::MissingManager, cx);
                })),
            )
        });

    let drop_zone = div()
        .id("setup-drop-zone")
        .w_full()
        .flex_1()
        .min_h(px(84.0))
        .px(px(12.0))
        .py(px(10.0))
        .rounded(theme::RADIUS_LG)
        .bg(theme::accent_blue_soft())
        .border_2()
        .border_dashed()
        .border_color(theme::border_blue())
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(4.0))
        .cursor_pointer()
        .hover(|h| h.border_color(theme::accent_blue()).bg(rgba(0x3b82f630)))
        .drag_over::<ExternalPaths>(|style, _paths, _window, _cx| {
            style
                .border_color(theme::accent_blue())
                .bg(rgba(0x3b82f638))
        })
        .on_click(cx.listener(|this, _ev, _window, cx| {
            this.prompt_pick_folder(None, cx);
        }))
        .child(
            div()
                .w(px(28.0))
                .h(px(28.0))
                .rounded(theme::RADIUS_PILL)
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .bg(theme::bg_surface())
                .border_1()
                .border_color(theme::border_blue())
                .text_base()
                .font_weight(FontWeight::BOLD)
                .text_color(theme::accent_blue())
                .child("+"),
        )
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::text_primary())
                .text_center()
                .child("拖入图片或文件夹"),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme::text_secondary())
                .text_center()
                .child("支持子目录递归 · 点击选文件夹"),
        );

    let import_row = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_shrink_0()
        .gap(px(8.0))
        .child(
            widgets::button(
                "setup-pick-files-btn",
                "选择图片",
                ButtonVariant::Primary,
                ButtonSize::Sm,
            )
            .flex_1()
            .min_w(px(0.0))
            .on_click(cx.listener(|this, _ev, _window, cx| {
                this.prompt_pick_files(None, cx);
            })),
        )
        .child(
            widgets::button(
                "setup-pick-folder-btn",
                "选择文件夹",
                ButtonVariant::Secondary,
                ButtonSize::Sm,
            )
            .flex_1()
            .min_w(px(0.0))
            .on_click(cx.listener(|this, _ev, _window, cx| {
                this.prompt_pick_folder(None, cx);
            })),
        );

    let progress_block = div()
        .w_full()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap(px(6.0))
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .min_w(px(0.0))
                        .child(widgets::section_label("已画进度").flex_shrink_0())
                        .child(if use_global {
                            widgets::badge(
                                "全局",
                                theme::accent_green(),
                                theme::accent_green_soft(),
                                Some(theme::border_green()),
                            )
                        } else {
                            widgets::badge(
                                "独立",
                                theme::accent_purple(),
                                theme::accent_purple_soft(),
                                Some(theme::border_purple()),
                            )
                        }),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .text_xs()
                        .font_family("Consolas")
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::accent_green())
                        .child(progress_text),
                ),
        )
        .child(widgets::progress_bar(ratio, theme::accent_green(), px(5.0)));

    let manage_row = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_shrink_0()
        .gap(px(8.0))
        .child(
            widgets::button(
                "setup-manage-library-btn",
                "管理素材库",
                ButtonVariant::Secondary,
                ButtonSize::Sm,
            )
            .flex_1()
            .min_w(px(0.0))
            .on_click(cx.listener(|this, _ev, _window, cx| {
                this.open_modal(ActiveModal::LibraryManager, cx);
            })),
        )
        .child(
            widgets::button(
                "setup-manage-history-btn",
                "已画记录",
                ButtonVariant::Secondary,
                ButtonSize::Sm,
            )
            .flex_1()
            .min_w(px(0.0))
            .on_click(cx.listener(|this, _ev, _window, cx| {
                this.open_modal(ActiveModal::HistoryManager, cx);
            })),
        );

    widgets::card()
        .p(px(12.0))
        .gap(px(10.0))
        .when(!is_compact, |el| {
            el.h_full().min_h(px(0.0)).overflow_hidden()
        })
        .when(is_compact, |el| el.w_full().flex_shrink_0())
        .child(header)
        .child(drop_zone)
        .child(import_row)
        .child(widgets::divider_h())
        .child(progress_block)
        .child(manage_row)
}

/// Zone 2 Right Card — Unified「练习配置」.
fn render_config_card(
    app: &RefFlowApp,
    is_compact: bool,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let settings = &app.data.settings;
    let is_class_mode = settings.is_class_mode;
    let playback_order = settings.playback_order;

    let mode_switch = inline_segmented_group()
        .child(
            inline_segmented_option("setup-mode-fixed", "固定时长", !is_class_mode).on_click(
                cx.listener(|this, _ev, _window, cx| {
                    this.data.settings.is_class_mode = false;
                    this.schedule_data_save(cx);
                    cx.notify();
                }),
            ),
        )
        .child(
            inline_segmented_option("setup-mode-class", "课堂模式", is_class_mode).on_click(
                cx.listener(|this, _ev, _window, cx| {
                    this.data.settings.is_class_mode = true;
                    this.schedule_data_save(cx);
                    cx.notify();
                }),
            ),
        );

    let order_switch = inline_segmented_group()
        .child(
            inline_segmented_option(
                "setup-order-random",
                "智能随机",
                playback_order == PlaybackOrder::Random,
            )
            .on_click(cx.listener(|this, _ev, _window, cx| {
                this.set_playback_order(PlaybackOrder::Random, cx);
            })),
        )
        .child(
            inline_segmented_option(
                "setup-order-ordered",
                "顺序循环",
                playback_order == PlaybackOrder::Ordered,
            )
            .on_click(cx.listener(|this, _ev, _window, cx| {
                this.set_playback_order(PlaybackOrder::Ordered, cx);
            })),
        );

    let top_bar = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .flex_shrink_0()
        .child(mode_switch)
        .child(order_switch);

    let middle_body = if is_class_mode {
        render_class_controls(app, is_compact, cx).into_any_element()
    } else {
        render_fixed_controls(app, cx).into_any_element()
    };

    widgets::card()
        .p(px(12.0))
        .gap(px(10.0))
        .when(!is_compact, |el| {
            el.h_full().min_h(px(0.0)).overflow_hidden()
        })
        .when(is_compact, |el| el.w_full().flex_shrink_0())
        .child(top_bar)
        .child(widgets::divider_h())
        .child(middle_body)
        .child(widgets::divider_h())
        .child(render_display_chips(app, cx))
}

fn render_fixed_controls(app: &RefFlowApp, cx: &mut Context<RefFlowApp>) -> impl IntoElement {
    let settings = &app.data.settings;
    let is_infinite = settings.is_infinite_duration();
    let duration = settings.duration;
    let count = settings.count;

    let dur_focused = app.text_focus == Some(TextInputTarget::DurationSecs);
    let dur_display = if dur_focused {
        app.text_draft.clone()
    } else if is_infinite {
        "∞".to_string()
    } else {
        duration.to_string()
    };
    let dur_unit = if !dur_focused && !is_infinite {
        Some("秒")
    } else {
        None
    };

    let count_focused = app.text_focus == Some(TextInputTarget::FixedCount);
    let count_display = if count_focused {
        app.text_draft.clone()
    } else {
        count.to_string()
    };
    let count_unit = if !count_focused { Some("张") } else { None };

    let duration_pills = DURATION_PRESETS.iter().fold(
        div().flex().flex_row().flex_wrap().gap(px(4.0)),
        |row, &(secs, label)| {
            let active = if secs == INFINITE_DURATION_SECS {
                is_infinite
            } else {
                !is_infinite && duration == secs
            };
            row.child(
                pill_button(format!("setup-dur-pill-{secs}"), label, active).on_click(cx.listener(
                    move |this, _ev, _window, cx| {
                        this.set_duration_secs(secs, cx);
                    },
                )),
            )
        },
    );

    let count_pills = COUNT_PRESETS.iter().fold(
        div().flex().flex_row().flex_wrap().gap(px(4.0)),
        |row, &(preset_count, label)| {
            let active = count == preset_count;
            row.child(
                pill_button(format!("setup-cnt-pill-{preset_count}"), label, active).on_click(
                    cx.listener(move |this, _ev, _window, cx| {
                        this.set_fixed_count(preset_count, cx);
                    }),
                ),
            )
        },
    );

    let duration_stepper = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .flex_shrink_0()
        .child(stepper_button("setup-dur-dec", "-15").on_click(cx.listener(
            |this, _ev, _window, cx| {
                let next = if this.data.settings.is_infinite_duration() {
                    600
                } else {
                    this.data.settings.duration.saturating_sub(15).max(1)
                };
                this.set_duration_secs(next, cx);
            },
        )))
        .child(
            numeric_input_box("setup-dur-input", 80.0, dur_display, dur_unit, dur_focused)
                .on_click(cx.listener(|this, _ev, _window, cx| {
                    let initial = if this.data.settings.is_infinite_duration() {
                        String::new()
                    } else {
                        this.data.settings.duration.to_string()
                    };
                    this.begin_text_input(TextInputTarget::DurationSecs, initial, cx);
                })),
        )
        .child(stepper_button("setup-dur-inc", "+15").on_click(cx.listener(
            |this, _ev, _window, cx| {
                let next = if this.data.settings.is_infinite_duration() {
                    INFINITE_DURATION_SECS
                } else {
                    this.data
                        .settings
                        .duration
                        .saturating_add(15)
                        .min(INFINITE_DURATION_SECS.saturating_sub(1))
                };
                this.set_duration_secs(next, cx);
            },
        )));

    let count_stepper = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .flex_shrink_0()
        .child(stepper_button("setup-cnt-dec", "-1").on_click(cx.listener(
            |this, _ev, _window, cx| {
                let next = this.data.settings.count.saturating_sub(1);
                this.set_fixed_count(next, cx);
            },
        )))
        .child(
            numeric_input_box(
                "setup-cnt-input",
                68.0,
                count_display,
                count_unit,
                count_focused,
            )
            .on_click(cx.listener(|this, _ev, _window, cx| {
                let initial = this.data.settings.count.to_string();
                this.begin_text_input(TextInputTarget::FixedCount, initial, cx);
            })),
        )
        .child(stepper_button("setup-cnt-inc", "+1").on_click(cx.listener(
            |this, _ev, _window, cx| {
                let next = this.data.settings.count.saturating_add(1).min(999);
                this.set_fixed_count(next, cx);
            },
        )));

    div()
        .w_full()
        .flex_1()
        .min_h(px(0.0))
        .flex()
        .flex_col()
        .justify_center()
        .gap(px(12.0))
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::text_secondary())
                                .child("单张时长"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child("点击数字可输入"),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(duration_pills)
                        .child(duration_stepper),
                ),
        )
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::text_secondary())
                                .child("每次张数"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child("0 = 全库跑一轮"),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(count_pills)
                        .child(count_stepper),
                ),
        )
}

fn render_class_controls(
    app: &RefFlowApp,
    is_compact: bool,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let stages = &app.data.class_stages;
    let settings = &app.data.settings;
    let alert_label = if settings.enable_stage_alert {
        "开"
    } else {
        "关"
    };
    let auto_label = if settings.auto_continue { "开" } else { "关" };

    let stage_rows = stages.iter().enumerate().fold(
        div()
            .id("setup-class-stages-scroll")
            .w_full()
            .flex_1()
            .min_h(px(60.0))
            .when(is_compact, |el| el.max_h(px(180.0)))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(5.0)),
        |col, (idx, stage)| {
            let dur_label = if stage.duration >= INFINITE_DURATION_SECS {
                "∞".to_string()
            } else {
                format!("{}秒", stage.duration)
            };
            let has_custom = !stage.stage_files.is_empty();
            let source_label = if has_custom {
                format!("专属 {} 张", stage.stage_files.len())
            } else {
                "全局库".to_string()
            };

            col.child(
                div()
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(theme::RADIUS_MD)
                    .bg(theme::bg_app())
                    .border_1()
                    .border_color(theme::border_subtle())
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .min_w(px(0.0))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme::text_secondary())
                                    .child(format!("阶段 {}", idx + 1)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family("Consolas")
                                    .text_color(theme::text_primary())
                                    .truncate()
                                    .child(format!("{dur_label} × {}张", stage.count)),
                            ),
                    )
                    .child(widgets::badge(
                        source_label,
                        if has_custom {
                            theme::accent_blue()
                        } else {
                            theme::text_muted()
                        },
                        if has_custom {
                            theme::accent_blue_soft()
                        } else {
                            theme::bg_control()
                        },
                        None,
                    )),
            )
        },
    );

    let break_summary = div()
        .w_full()
        .flex_shrink_0()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .px(px(8.0))
        .py(px(4.0))
        .rounded(theme::RADIUS_MD)
        .bg(theme::bg_app())
        .border_1()
        .border_color(theme::border_subtle())
        .child(
            div()
                .min_w(px(0.0))
                .text_xs()
                .text_color(theme::text_secondary())
                .child(format!(
                    "阶段休息提示: {alert_label} · 休息 {} 秒 · 自动继续: {auto_label}",
                    settings.break_duration
                )),
        )
        .child(
            widgets::button(
                "setup-adjust-break-btn",
                "调整",
                ButtonVariant::Ghost,
                ButtonSize::Xs,
            )
            .h(px(20.0))
            .on_click(cx.listener(|this, _ev, _window, cx| {
                this.open_modal(ActiveModal::ClassEditor, cx);
            })),
        );

    div()
        .w_full()
        .flex_1()
        .min_h(px(0.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .w_full()
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text_secondary())
                        .child(format!("课堂阶段 ({})", stages.len())),
                )
                .child(
                    widgets::button(
                        "setup-edit-stages-btn",
                        "编辑阶段",
                        ButtonVariant::Primary,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(|this, _ev, _window, cx| {
                        this.open_modal(ActiveModal::ClassEditor, cx);
                    })),
                ),
        )
        .child(stage_rows)
        .child(break_summary)
}

fn render_display_chips(app: &RefFlowApp, cx: &mut Context<RefFlowApp>) -> impl IntoElement {
    let settings = &app.data.settings;
    let fit_mode = settings.fit_mode;
    let prefer_undrawn = settings.prefer_undrawn;
    let grayscale = settings.grayscale;
    let flip_h = settings.flip_horizontal;
    let random_flip = settings.random_flip;
    let sound_enabled = settings.sound_enabled;

    let fit_switch = inline_segmented_group()
        .child(
            inline_segmented_option(
                "setup-fit-contain",
                "完整适应",
                fit_mode == FitMode::Contain,
            )
            .on_click(cx.listener(|this, _ev, _window, cx| {
                this.set_fit_mode(FitMode::Contain, cx);
            })),
        )
        .child(
            inline_segmented_option("setup-fit-cover", "填充裁剪", fit_mode == FitMode::Cover)
                .on_click(cx.listener(|this, _ev, _window, cx| {
                    this.set_fit_mode(FitMode::Cover, cx);
                })),
        );

    let row_1 = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(fit_switch)
        .child(
            toggle_chip("setup-prefer-undrawn-chip", "优先未画", prefer_undrawn).on_click(
                cx.listener(|this, _ev, _window, cx| {
                    this.data.settings.prefer_undrawn = !this.data.settings.prefer_undrawn;
                    this.schedule_data_save(cx);
                    cx.notify();
                }),
            ),
        );

    let row_2 = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(6.0))
        .child(
            toggle_chip("setup-toggle-grayscale", "黑白 G", grayscale).on_click(cx.listener(
                |this, _ev, _window, cx| {
                    this.data.settings.grayscale = !this.data.settings.grayscale;
                    this.schedule_data_save(cx);
                    cx.notify();
                },
            )),
        )
        .child(
            toggle_chip("setup-toggle-flip-h", "水平翻转 H", flip_h).on_click(cx.listener(
                |this, _ev, _window, cx| {
                    this.data.settings.flip_horizontal = !this.data.settings.flip_horizontal;
                    this.schedule_data_save(cx);
                    cx.notify();
                },
            )),
        )
        .child(
            toggle_chip("setup-toggle-random-flip", "随机翻转", random_flip).on_click(cx.listener(
                |this, _ev, _window, cx| {
                    this.data.settings.random_flip = !this.data.settings.random_flip;
                    this.schedule_data_save(cx);
                    cx.notify();
                },
            )),
        )
        .child(
            toggle_chip("setup-toggle-sound", "提示音效", sound_enabled).on_click(cx.listener(
                |this, _ev, _window, cx| {
                    this.data.settings.sound_enabled = !this.data.settings.sound_enabled;
                    this.schedule_data_save(cx);
                    cx.notify();
                },
            )),
        );

    div()
        .w_full()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap(px(8.0))
        .child(row_1)
        .child(row_2)
}

/// Zone 3 — Fixed 54px bottom launch bar.
fn render_launch_bar(
    app: &RefFlowApp,
    can_start: bool,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let estimate = app.estimated_session_label();
    let in_session = app.is_in_session();

    let start_btn = div()
        .id("setup-start-btn")
        .h(px(34.0))
        .px(px(22.0))
        .rounded(theme::RADIUS_LG)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .whitespace_nowrap()
        .text_sm()
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .when(can_start, |el| {
            el.bg(theme::accent_blue())
                .border_1()
                .border_color(theme::accent_indigo())
                .text_color(theme::text_primary())
                .shadow_lg()
                .hover(|h| h.bg(theme::accent_indigo()))
                .active(|a| a.opacity(0.88))
        })
        .when(!can_start, |el| {
            el.bg(theme::bg_control())
                .border_1()
                .border_color(theme::border_strong())
                .text_color(theme::text_muted())
                .opacity(0.65)
                .hover(|h| h.opacity(0.8))
        })
        .on_click(cx.listener(|this, _ev, window, cx| {
            this.start_practice_clicked(window, cx);
        }))
        .child("开始练习");

    div()
        .w_full()
        .h(px(54.0))
        .flex_shrink_0()
        .px(px(16.0))
        .bg(theme::bg_surface())
        .border_t_1()
        .border_color(theme::border_subtle())
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .min_w(px(0.0))
                .child(
                    div()
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child("预计耗时"),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .font_family("Consolas")
                        .text_color(theme::text_primary())
                        .child(estimate),
                )
                .when(in_session, |el| {
                    el.child(widgets::badge(
                        "练习窗口进行中",
                        theme::accent_green(),
                        theme::accent_green_soft(),
                        Some(theme::border_green()),
                    ))
                })
                .when(!in_session && !can_start, |el| {
                    el.child(widgets::badge(
                        "请先导入素材",
                        theme::accent_amber(),
                        theme::accent_amber_soft(),
                        Some(theme::border_amber()),
                    ))
                }),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .flex_shrink_0()
                .child(
                    widgets::button(
                        "setup-preview-queue-btn",
                        "预览队列",
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                    )
                    .on_click(cx.listener(|this, _ev, _window, cx| {
                        this.open_queue_preview(cx);
                    })),
                )
                .when(in_session, |el| {
                    el.child(
                        widgets::button(
                            "setup-stop-session-btn",
                            "结束练习",
                            ButtonVariant::Danger,
                            ButtonSize::Md,
                        )
                        .on_click(cx.listener(|this, _ev, window, cx| {
                            this.stop_session_to_setup(window, cx);
                        })),
                    )
                    .child(
                        widgets::button(
                            "setup-focus-player-btn",
                            "回到练习窗",
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                        )
                        .on_click(cx.listener(|this, _ev, _window, cx| {
                            this.focus_player_window(cx);
                        })),
                    )
                })
                .when(!in_session, |el| el.child(start_btn)),
        )
}

fn inline_segmented_group() -> gpui::Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(theme::RADIUS_LG)
        .bg(theme::bg_app())
        .border_1()
        .border_color(theme::border_subtle())
}

fn inline_segmented_option(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(24.0))
        .px(px(10.0))
        .rounded(theme::RADIUS_MD)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .whitespace_nowrap()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .when(active, |el| {
            el.bg(theme::accent_blue())
                .text_color(theme::text_primary())
        })
        .when(!active, |el| {
            el.text_color(theme::text_secondary())
                .hover(|h| h.bg(theme::bg_control()).text_color(theme::text_primary()))
        })
        .active(|a| a.opacity(0.85))
        .child(label.into())
}

fn pill_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(26.0))
        .px(px(8.0))
        .rounded(theme::RADIUS_PILL)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .whitespace_nowrap()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .border_1()
        .when(active, |el| {
            el.bg(theme::accent_blue())
                .border_color(theme::accent_blue())
                .text_color(theme::text_primary())
        })
        .when(!active, |el| {
            el.bg(theme::bg_control())
                .border_color(theme::border_subtle())
                .text_color(theme::text_secondary())
                .hover(|h| {
                    h.bg(theme::bg_control_hover())
                        .border_color(theme::border_strong())
                        .text_color(theme::text_primary())
                })
        })
        .active(|a| a.opacity(0.85))
        .child(label.into())
}

fn stepper_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(26.0))
        .px(px(7.0))
        .rounded(theme::RADIUS_MD)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .whitespace_nowrap()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .font_family("Consolas")
        .cursor_pointer()
        .bg(theme::bg_control())
        .border_1()
        .border_color(theme::border_strong())
        .text_color(theme::text_primary())
        .hover(|h| h.bg(theme::bg_control_hover()))
        .active(|a| a.opacity(0.85))
        .child(label.into())
}

fn numeric_input_box(
    id: impl Into<ElementId>,
    width: f32,
    display: String,
    unit_hint: Option<&'static str>,
    focused: bool,
) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .w(px(width))
        .h(px(26.0))
        .px(px(6.0))
        .rounded(theme::RADIUS_MD)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(2.0))
        .bg(theme::bg_app())
        .border_1()
        .border_color(if focused {
            theme::accent_blue()
        } else {
            theme::border_strong()
        })
        .cursor_pointer()
        .hover(|h| {
            if focused {
                h.border_color(theme::accent_blue())
            } else {
                h.border_color(theme::text_secondary())
            }
        })
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .font_family("Consolas")
                .text_color(theme::text_primary())
                .child(display),
        )
        .when_some(unit_hint, |el, unit| {
            el.child(div().text_xs().text_color(theme::text_muted()).child(unit))
        })
        .when(focused, |el| {
            el.child(div().w(px(1.5)).h(px(13.0)).bg(theme::accent_blue()))
        })
}

fn toggle_chip(
    id: impl Into<ElementId>,
    label: &'static str,
    checked: bool,
) -> Stateful<gpui::Div> {
    let text = if checked {
        format!("✓ {label}")
    } else {
        label.to_string()
    };

    div()
        .id(id)
        .h(px(26.0))
        .px(px(10.0))
        .rounded(theme::RADIUS_MD)
        .border_1()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .whitespace_nowrap()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .when(checked, |el| {
            el.bg(theme::accent_blue_soft())
                .border_color(theme::border_blue())
                .text_color(theme::accent_blue())
                .hover(|h| h.bg(rgba(0x3b82f636)))
        })
        .when(!checked, |el| {
            el.bg(theme::bg_app())
                .border_color(theme::border_subtle())
                .text_color(theme::text_secondary())
                .hover(|h| {
                    h.bg(theme::bg_control())
                        .border_color(theme::border_strong())
                        .text_color(theme::text_primary())
                })
        })
        .active(|a| a.opacity(0.85))
        .child(text)
}
