use gpui::prelude::FluentBuilder;
use gpui::{
    Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::app_state::RefFlowApp;
use crate::ui::theme;
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

/// Renders the Missing Files Manager modal for inspecting, removing, or relinking broken paths.
pub fn render_missing_modal(
    app: &mut RefFlowApp,
    _window: &mut Window,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let missing_items: Vec<(String, String, String)> = app
        .data
        .library
        .iter()
        .filter(|item| app.is_item_missing(item))
        .map(|item| {
            (
                item.id.clone(),
                item.name.clone(),
                item.path.clone().unwrap_or_default(),
            )
        })
        .collect();

    let missing_count = missing_items.len();
    let is_relinking = app.is_relinking;

    let subtitle: SharedString = if missing_count == 0 {
        "全部素材路径均正常可用".into()
    } else {
        format!("检测到 {missing_count} 个路径失效的素材").into()
    };

    let close_x = widgets::button("missing-close-x", "✕", ButtonVariant::Ghost, ButtonSize::Sm)
        .on_click(cx.listener(|app, _, _, cx| {
            app.close_modal(cx);
        }));

    let safety_notice = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(theme::SPACE_2)
        .px(theme::SPACE_3)
        .py(theme::SPACE_2)
        .rounded(theme::RADIUS_LG)
        .bg(theme::accent_amber_soft())
        .border_1()
        .border_color(theme::border_amber())
        .child(widgets::badge(
            "安全提示",
            theme::accent_amber(),
            theme::bg_elevated(),
            Some(theme::border_amber()),
        ))
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_xs()
                .text_color(theme::text_primary())
                .child("移除索引不会删除硬盘上的原图文件，仅从 RefFlow 本地清单中移除记录。"),
        );

    let list_content = if missing_items.is_empty() {
        widgets::empty_state(
            "✓",
            "没有检测到丢失文件",
            "所有已导入的参考图都能在原路径正常访问；移动文件夹后可点击下方“重新检测”。",
        )
        .into_any_element()
    } else {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(theme::SPACE_2)
            .children(
                missing_items
                    .into_iter()
                    .enumerate()
                    .map(|(idx, (id, name, path))| {
                        let path_display = if path.is_empty() {
                            "（未记录文件路径）".to_string()
                        } else {
                            path
                        };

                        div()
                            .id(("missing-row", idx))
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(theme::SPACE_3)
                            .px(theme::SPACE_3)
                            .py(theme::SPACE_2)
                            .rounded(theme::RADIUS_LG)
                            .bg(theme::bg_app())
                            .border_1()
                            .border_color(theme::border_subtle())
                            .hover(|h| h.border_color(theme::border_strong()))
                            .child(
                                div()
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .rounded(theme::RADIUS_MD)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .bg(theme::danger_red_soft())
                                    .border_1()
                                    .border_color(theme::border_red())
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme::accent_amber())
                                    .child("!"),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(theme::text_primary())
                                            .truncate()
                                            .child(name),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme::text_muted())
                                            .truncate()
                                            .child(path_display),
                                    ),
                            )
                            .child(
                                widgets::button(
                                    ("missing-remove", idx),
                                    "移除索引",
                                    ButtonVariant::Secondary,
                                    ButtonSize::Xs,
                                )
                                .on_click(cx.listener(
                                    move |app, _, _, cx| {
                                        app.remove_single_library_item(&id, cx);
                                    },
                                )),
                            )
                    }),
            )
            .into_any_element()
    };

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(theme::SPACE_3)
        .child(safety_notice)
        .child(list_content);

    let relink_label = if is_relinking {
        "正在扫描..."
    } else {
        "选择新目录重定位"
    };
    let relink_btn = widgets::button(
        "missing-relink-btn",
        relink_label,
        ButtonVariant::Primary,
        ButtonSize::Sm,
    )
    .when(is_relinking, |el| el.opacity(0.6).cursor_default())
    .when(!is_relinking, |el| {
        el.on_click(cx.listener(|app, _, _, cx| {
            app.prompt_relink_missing(cx);
        }))
    });

    let clear_btn = widgets::button(
        "missing-clear-btn",
        "清空失效索引",
        ButtonVariant::Danger,
        ButtonSize::Sm,
    )
    .when(missing_count == 0, |el| el.opacity(0.45).cursor_default())
    .when(missing_count > 0, |el| {
        el.on_click(cx.listener(|app, _, _, cx| {
            app.remove_missing_from_library(cx);
        }))
    });

    let recheck_btn = widgets::button(
        "missing-recheck-btn",
        "重新检测",
        ButtonVariant::Secondary,
        ButtonSize::Sm,
    )
    .on_click(cx.listener(|app, _, _, cx| {
        app.run_missing_check(cx);
    }));

    let close_btn = widgets::button(
        "missing-close-btn",
        "关闭",
        ButtonVariant::Ghost,
        ButtonSize::Sm,
    )
    .on_click(cx.listener(|app, _, _, cx| {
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
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(theme::SPACE_2)
                .child(relink_btn)
                .child(clear_btn),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(theme::SPACE_2)
                .child(recheck_btn)
                .child(close_btn),
        )
        .into_any_element();

    widgets::modal_shell(
        "missing-manager-modal",
        px(780.0),
        px(620.0),
        "丢失文件管理",
        Some(subtitle),
        close_x,
        body,
        Some(footer),
    )
}
