use gpui::prelude::FluentBuilder;
use gpui::{
    Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::app_state::{RefFlowApp, TextInputTarget};
use crate::ui::theme;
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

struct PresetRowData {
    id: String,
    name: String,
    image_count: usize,
    is_class_mode: bool,
    use_global_history: bool,
    local_history_count: usize,
    is_active: bool,
}

/// Renders the Preset Manager modal (create, switch, save, exit, delete with inline confirm).
pub fn render_preset_modal(
    app: &mut RefFlowApp,
    _window: &mut Window,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let is_name_focused = matches!(app.text_focus, Some(TextInputTarget::PresetName));
    let displayed_name = if is_name_focused {
        app.text_draft.clone()
    } else {
        app.preset_ui.name_draft.clone()
    };
    let use_local_history = app.preset_ui.use_local_history;
    let confirm_delete_id = app.preset_ui.confirm_delete_id.clone();
    let active_id = app.current_preset_id.clone();
    let active_preset_name = app.active_preset().map(|p| p.name.clone());
    let is_dirty = app.is_current_preset_dirty();

    let rows: Vec<PresetRowData> = app
        .data
        .presets
        .iter()
        .map(|preset| PresetRowData {
            id: preset.id.clone(),
            name: preset.name.clone(),
            image_count: preset.saved_paths.len(),
            is_class_mode: preset.settings.is_class_mode,
            use_global_history: preset.use_global_history,
            local_history_count: preset.local_history.len(),
            is_active: active_id.as_deref() == Some(preset.id.as_str()),
        })
        .collect();

    let create_input_box = div()
        .id("preset-name-input")
        .flex_1()
        .min_w(px(0.0))
        .h(px(34.0))
        .px(theme::SPACE_3)
        .rounded(theme::RADIUS_LG)
        .bg(theme::bg_app())
        .border_1()
        .cursor_pointer()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .overflow_hidden()
        .when(is_name_focused, |el| el.border_color(theme::accent_blue()))
        .when(!is_name_focused, |el| {
            el.border_color(theme::border_strong())
                .hover(|h| h.border_color(theme::border_blue()))
        })
        .on_click(cx.listener(|app, _ev, window, cx| {
            let initial = app.preset_ui.name_draft.clone();
            let focus_handle = app.focus_handle.clone();
            window.focus(&focus_handle, cx);
            app.begin_text_input(TextInputTarget::PresetName, initial, cx);
        }))
        .child(if displayed_name.is_empty() && !is_name_focused {
            div()
                .text_sm()
                .text_color(theme::text_muted())
                .truncate()
                .child("输入预设名称（例如：人体速写 60s）...")
        } else {
            div()
                .text_sm()
                .text_color(theme::text_primary())
                .truncate()
                .child(displayed_name)
        })
        .when(is_name_focused, |el| {
            el.child(
                div()
                    .w(px(1.5))
                    .h(px(14.0))
                    .flex_shrink_0()
                    .bg(theme::accent_blue()),
            )
        });

    let create_section = widgets::card()
        .gap(theme::SPACE_3)
        .child(widgets::section_label("保存当前工作区为新预设"))
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(theme::SPACE_2)
                .child(create_input_box)
                .child(
                    widgets::button(
                        "preset-create-btn",
                        "创建并切换",
                        ButtonVariant::Primary,
                        ButtonSize::Md,
                    )
                    .on_click(cx.listener(|app, _ev, _window, cx| {
                        let name = if matches!(app.text_focus, Some(TextInputTarget::PresetName)) {
                            app.text_focus = None;
                            std::mem::take(&mut app.text_draft)
                        } else {
                            app.preset_ui.name_draft.clone()
                        };
                        let local = app.preset_ui.use_local_history;
                        app.create_preset(name, local, cx);
                    })),
                ),
        )
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(theme::SPACE_3)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .min_w(px(0.0))
                        .flex_1()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme::text_primary())
                                .child("使用独立已画记录（不污染全局记录）"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_muted())
                                .child("开启后该预设将维护独立的已画集合，切换时互不干扰"),
                        ),
                )
                .child(
                    widgets::toggle_switch("preset-local-history-toggle", use_local_history)
                        .on_click(cx.listener(|app, _ev, _window, cx| {
                            app.preset_ui.use_local_history = !app.preset_ui.use_local_history;
                            cx.notify();
                        })),
                ),
        );

    let active_bar = active_preset_name.map(|name| {
        div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(theme::SPACE_3)
            .px(theme::SPACE_4)
            .py(theme::SPACE_3)
            .rounded(theme::RADIUS_LG)
            .border_1()
            .when(is_dirty, |el| {
                el.bg(theme::accent_amber_soft())
                    .border_color(theme::border_amber())
            })
            .when(!is_dirty, |el| {
                el.bg(theme::accent_blue_soft())
                    .border_color(theme::border_blue())
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(theme::SPACE_2)
                    .min_w(px(0.0))
                    .flex_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::text_secondary())
                            .flex_shrink_0()
                            .child("当前预设"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::text_primary())
                            .truncate()
                            .child(name),
                    )
                    .child(if is_dirty {
                        widgets::badge(
                            "未保存修改",
                            theme::accent_amber(),
                            theme::accent_amber_soft(),
                            Some(theme::border_amber()),
                        )
                    } else {
                        widgets::badge(
                            "已同步",
                            theme::accent_green(),
                            theme::accent_green_soft(),
                            Some(theme::border_green()),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(theme::SPACE_2)
                    .flex_shrink_0()
                    .child(
                        widgets::button(
                            "preset-save-current-btn",
                            "保存当前修改",
                            if is_dirty {
                                ButtonVariant::Warning
                            } else {
                                ButtonVariant::Secondary
                            },
                            ButtonSize::Sm,
                        )
                        .on_click(cx.listener(|app, _ev, _window, cx| {
                            app.save_current_preset(cx);
                        })),
                    )
                    .child(
                        widgets::button(
                            "preset-exit-btn",
                            "退出预设",
                            ButtonVariant::Ghost,
                            ButtonSize::Sm,
                        )
                        .on_click(cx.listener(|app, _ev, _window, cx| {
                            app.request_exit_preset(cx);
                        })),
                    ),
            )
    });

    let mut list_container = div().w_full().flex().flex_col().gap(theme::SPACE_2);
    list_container = list_container.child(widgets::section_label(format!(
        "已保存预设 ({})",
        rows.len()
    )));

    if rows.is_empty() {
        list_container = list_container.child(widgets::empty_state(
            "◈",
            "暂无已保存预设",
            "在上方输入名称并点击“创建并切换”即可保存当前设置、素材库与课程阶段",
        ));
    } else {
        for (idx, row) in rows.into_iter().enumerate() {
            let is_confirming = confirm_delete_id.as_deref() == Some(row.id.as_str());
            let load_id = row.id.clone();
            let ask_delete_id = row.id.clone();
            let confirm_del_id = row.id.clone();

            let mode_badge = if row.is_class_mode {
                widgets::badge(
                    "课堂",
                    theme::accent_purple(),
                    theme::accent_purple_soft(),
                    Some(theme::border_purple()),
                )
            } else {
                widgets::badge(
                    "固定",
                    theme::accent_blue(),
                    theme::accent_blue_soft(),
                    Some(theme::border_blue()),
                )
            };

            let history_badge = if row.use_global_history {
                widgets::badge(
                    "全局记录",
                    theme::text_secondary(),
                    theme::bg_control(),
                    Some(theme::border_subtle()),
                )
            } else {
                widgets::badge(
                    format!("独立记录 ({})", row.local_history_count),
                    theme::accent_green(),
                    theme::accent_green_soft(),
                    Some(theme::border_green()),
                )
            };

            let mut actions = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(theme::SPACE_2)
                .flex_shrink_0();

            if row.is_active {
                actions = actions.child(widgets::badge(
                    "使用中",
                    theme::accent_blue(),
                    theme::accent_blue_soft(),
                    Some(theme::border_blue()),
                ));
            } else {
                actions = actions.child(
                    widgets::button(
                        SharedString::from(format!("preset-load-{idx}")),
                        "加载",
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                    )
                    .on_click(cx.listener(move |app, _ev, _window, cx| {
                        app.request_load_preset(load_id.clone(), cx);
                    })),
                );
            }

            if is_confirming {
                actions = actions
                    .child(
                        widgets::button(
                            SharedString::from(format!("preset-confirm-del-{idx}")),
                            "确认删除",
                            ButtonVariant::Danger,
                            ButtonSize::Sm,
                        )
                        .on_click(cx.listener(
                            move |app, _ev, _window, cx| {
                                app.delete_preset(&confirm_del_id, cx);
                            },
                        )),
                    )
                    .child(
                        widgets::button(
                            SharedString::from(format!("preset-cancel-del-{idx}")),
                            "取消",
                            ButtonVariant::Ghost,
                            ButtonSize::Sm,
                        )
                        .on_click(cx.listener(|app, _ev, _window, cx| {
                            app.preset_ui.confirm_delete_id = None;
                            cx.notify();
                        })),
                    );
            } else {
                actions = actions.child(
                    widgets::button(
                        SharedString::from(format!("preset-del-{idx}")),
                        "删除",
                        ButtonVariant::Ghost,
                        ButtonSize::Sm,
                    )
                    .on_click(cx.listener(move |app, _ev, _window, cx| {
                        app.preset_ui.confirm_delete_id = Some(ask_delete_id.clone());
                        cx.notify();
                    })),
                );
            }

            let row_el = div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(theme::SPACE_3)
                .px(theme::SPACE_4)
                .py(theme::SPACE_3)
                .rounded(theme::RADIUS_LG)
                .bg(theme::bg_elevated())
                .border_1()
                .border_color(if row.is_active {
                    theme::border_blue()
                } else {
                    theme::border_subtle()
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .min_w(px(0.0))
                        .flex_1()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::text_primary())
                                .truncate()
                                .child(row.name),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap(theme::SPACE_2)
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_secondary())
                                        .child(format!("{} 张图片", row.image_count)),
                                )
                                .child(mode_badge)
                                .child(history_badge),
                        ),
                )
                .child(actions);

            list_container = list_container.child(row_el);
        }
    }

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(theme::SPACE_4)
        .child(create_section)
        .when_some(active_bar, |el, bar| el.child(bar))
        .child(list_container);

    let close_btn = widgets::button(
        "preset-modal-close",
        "×",
        ButtonVariant::Ghost,
        ButtonSize::Sm,
    )
    .on_click(cx.listener(|app, _ev, _window, cx| {
        app.close_modal(cx);
    }));

    let footer = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(theme::SPACE_2)
        .child(
            widgets::button(
                "preset-reset-defaults-btn",
                "恢复默认设置",
                ButtonVariant::Secondary,
                ButtonSize::Md,
            )
            .on_click(cx.listener(|app, _ev, _window, cx| {
                app.request_reset_defaults(cx);
            })),
        )
        .child(
            widgets::button(
                "preset-footer-close-btn",
                "关闭",
                ButtonVariant::Ghost,
                ButtonSize::Md,
            )
            .on_click(cx.listener(|app, _ev, _window, cx| {
                app.close_modal(cx);
            })),
        );

    widgets::modal_shell(
        "preset-modal",
        px(640.0),
        px(720.0),
        "预设管理",
        Some(SharedString::from(
            "保存当前参数、阶段与素材库配置，支持独立已画记录与快速切换",
        )),
        close_btn,
        body,
        Some(footer.into_any_element()),
    )
}
