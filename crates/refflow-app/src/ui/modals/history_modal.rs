use std::collections::BTreeMap;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    Context, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement, RenderImage,
    SharedString, StatefulInteractiveElement, Styled, StyledImage, Window, div, img, px,
};
use refflow_core::{FileId, LibraryItem};

use crate::app_state::RefFlowApp;
use crate::ui::theme;
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

struct HistoryEntry {
    id: FileId,
    item: LibraryItem,
    in_library: bool,
    has_path: bool,
    times: u32,
    thumb: Option<Arc<RenderImage>>,
    thumb_failed: bool,
}

fn short_file_id(id: &str) -> String {
    id.chars().take(8).collect()
}

/// Renders the Drawn History Manager modal.
///
/// Bug #10 fix: selection state strictly uses `app.history_ui.selected_ids` and
/// `app.history_ui.last_clicked_idx`, completely isolated from `app.library_ui.selected_ids`.
pub fn render_history_modal(
    app: &mut RefFlowApp,
    _window: &mut Window,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let show_all = app.history_ui.show_all;
    let active_history = app.active_history_cloned();
    let total_history_count = active_history.len();
    let uses_global = app.active_uses_global_history();

    let mut lib_by_id: BTreeMap<FileId, LibraryItem> = BTreeMap::new();
    for item in &app.data.library {
        lib_by_id
            .entry(item.id.clone())
            .or_insert_with(|| item.clone());
    }

    let in_lib_count = active_history
        .iter()
        .filter(|id| lib_by_id.contains_key(*id))
        .count();

    let mut pending_items: Vec<(FileId, LibraryItem, bool, bool, u32)> = Vec::new();
    for id in &active_history {
        let times = app.data.practice_stats.get(id).map_or(0, |s| s.times);
        if let Some(lib_item) = lib_by_id.get(id) {
            pending_items.push((
                id.clone(),
                lib_item.clone(),
                true,
                lib_item.has_path(),
                times,
            ));
        } else if show_all {
            if let Some(path_str) = app.data.history_paths.get(id) {
                let mut item = LibraryItem::from_path(path_str);
                item.id = id.clone();
                let has_path = item.has_path();
                pending_items.push((id.clone(), item, false, has_path, times));
            } else {
                let item = LibraryItem {
                    name: format!("已移除素材 ({})", short_file_id(id)),
                    path: None,
                    relative_path: None,
                    size: 0,
                    last_modified: 0,
                    mime_type: "image/*".to_string(),
                    group_name: "历史记录".to_string(),
                    id: id.clone(),
                    is_restored: true,
                };
                pending_items.push((id.clone(), item, false, false, times));
            }
        }
    }

    let mut entries = Vec::with_capacity(pending_items.len());
    for (id, item, in_library, has_path, times) in pending_items {
        let thumb = if has_path {
            app.thumbnail_for(&item)
        } else {
            None
        };
        let thumb_failed = has_path && app.is_thumb_failed(&item);
        entries.push(HistoryEntry {
            id,
            item,
            in_library,
            has_path,
            times,
            thumb,
            thumb_failed,
        });
    }

    let visible_ids: Vec<FileId> = entries.iter().map(|e| e.id.clone()).collect();
    let visible_count = visible_ids.len();
    let selected_ids = app.history_ui.selected_ids.clone();
    let selected_total_count = selected_ids.len();
    let visible_selected_count = visible_ids
        .iter()
        .filter(|id| selected_ids.contains(*id))
        .count();
    let all_visible_selected = visible_count > 0 && visible_selected_count == visible_count;

    let scope_label = if uses_global {
        "全局已画库"
    } else {
        "预设独立已画库"
    };
    let subtitle: SharedString =
        format!("{scope_label} · 共 {total_history_count} 条记录（当前库内 {in_lib_count} 条）")
            .into();

    let close_x = widgets::button("history-close-x", "✕", ButtonVariant::Ghost, ButtonSize::Sm)
        .on_click(cx.listener(|app, _, _, cx| {
            app.close_modal(cx);
        }));

    let in_lib_btn = widgets::button(
        "history-mode-inlib",
        format!("仅当前库 ({in_lib_count})"),
        if !show_all {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Ghost
        },
        ButtonSize::Sm,
    )
    .on_click(cx.listener(|app, _, _, cx| {
        if app.history_ui.show_all {
            app.history_ui.show_all = false;
            app.history_ui.last_clicked_idx = None;
            let in_lib_ids: std::collections::BTreeSet<FileId> =
                app.data.library.iter().map(|i| i.id.clone()).collect();
            app.history_ui
                .selected_ids
                .retain(|id| in_lib_ids.contains(id));
            cx.notify();
        }
    }));

    let all_btn = widgets::button(
        "history-mode-all",
        format!("完整记录 ({total_history_count})"),
        if show_all {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Ghost
        },
        ButtonSize::Sm,
    )
    .on_click(cx.listener(|app, _, _, cx| {
        if !app.history_ui.show_all {
            app.history_ui.show_all = true;
            app.history_ui.last_clicked_idx = None;
            cx.notify();
        }
    }));

    let segmented_toggle = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(theme::RADIUS_LG)
        .bg(theme::bg_app())
        .border_1()
        .border_color(theme::border_subtle())
        .child(in_lib_btn)
        .child(all_btn);

    let select_all_ids = visible_ids.clone();
    let select_all_btn = widgets::button(
        "history-select-all",
        if all_visible_selected {
            "取消全选"
        } else {
            "全选"
        },
        ButtonVariant::Secondary,
        ButtonSize::Sm,
    )
    .when(visible_count == 0, |el| el.opacity(0.45).cursor_default())
    .when(visible_count > 0, |el| {
        el.on_click(cx.listener(move |app, _, _, cx| {
            let already_all = select_all_ids
                .iter()
                .all(|id| app.history_ui.selected_ids.contains(id));
            if already_all {
                for id in &select_all_ids {
                    app.history_ui.selected_ids.remove(id);
                }
            } else {
                for id in &select_all_ids {
                    app.history_ui.selected_ids.insert(id.clone());
                }
            }
            app.history_ui.last_clicked_idx = None;
            cx.notify();
        }))
    });

    let batch_undraw_btn = widgets::button(
        "history-batch-undraw",
        "取消选中项的已画标记",
        ButtonVariant::Secondary,
        ButtonSize::Sm,
    )
    .when(selected_total_count == 0, |el| {
        el.opacity(0.45).cursor_default()
    })
    .when(selected_total_count > 0, |el| {
        el.on_click(cx.listener(|app, _, _, cx| {
            app.batch_undraw_history_selected(cx);
        }))
    });

    let clear_all_btn = widgets::button(
        "history-clear-all",
        "清空全部（不可撤销）",
        ButtonVariant::Danger,
        ButtonSize::Sm,
    )
    .when(total_history_count == 0, |el| {
        el.opacity(0.45).cursor_default()
    })
    .when(total_history_count > 0, |el| {
        el.on_click(cx.listener(|app, _, _, cx| {
            app.clear_all_history_and_stats(cx);
        }))
    });

    let toolbar = div()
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
                .flex_wrap()
                .gap(theme::SPACE_2)
                .child(segmented_toggle)
                .when(selected_total_count > 0, |el| {
                    el.child(widgets::badge(
                        format!("已选 {selected_total_count} 项"),
                        theme::accent_blue(),
                        theme::accent_blue_soft(),
                        Some(theme::border_blue()),
                    ))
                }),
        )
        .child(
            div()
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
                        .gap(theme::SPACE_2)
                        .child(select_all_btn)
                        .child(batch_undraw_btn),
                )
                .child(clear_all_btn),
        );

    let list_content = if entries.is_empty() {
        let (title, hint) = if !show_all && total_history_count > 0 {
            (
                "当前素材库内没有已画记录",
                "可切换到“完整记录”查看已移出当前素材库的历史条目。",
            )
        } else {
            (
                "暂无已画历史记录",
                "完成速写练习后，系统会自动在此记录已画过的参考图。",
            )
        };
        widgets::empty_state("◷", title, hint).into_any_element()
    } else {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(theme::SPACE_2)
            .children(entries.into_iter().enumerate().map(|(idx, entry)| {
                let is_selected = selected_ids.contains(&entry.id);
                let path_opt = entry.item.path.clone();
                let path_display = path_opt
                    .clone()
                    .unwrap_or_else(|| "原始路径未记录（无法预览或打开目录）".to_string());

                let range_ids = visible_ids.clone();
                let id_for_select = entry.id.clone();
                let id_for_undraw = entry.id.clone();
                let item_for_preview = entry.item.clone();
                let path_for_reveal = path_opt.clone();

                let thumb_el = div()
                    .w(px(56.0))
                    .h(px(56.0))
                    .rounded(theme::RADIUS_MD)
                    .bg(theme::bg_canvas())
                    .border_1()
                    .border_color(theme::border_subtle())
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .child(if let Some(thumb_img) = entry.thumb {
                        img(thumb_img)
                            .w_full()
                            .h_full()
                            .object_fit(ObjectFit::Contain)
                            .into_any_element()
                    } else if !entry.has_path {
                        div()
                            .text_sm()
                            .text_color(theme::text_muted())
                            .child("∅")
                            .into_any_element()
                    } else if entry.thumb_failed {
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme::accent_amber())
                            .child("!")
                            .into_any_element()
                    } else {
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child("…")
                            .into_any_element()
                    });

                let selectable_area = div()
                    .id(("hist-select", idx))
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(theme::SPACE_3)
                    .cursor_pointer()
                    .on_click(cx.listener(move |app, event: &gpui::ClickEvent, _, cx| {
                        let mods = event.modifiers();
                        if mods.shift {
                            if let Some(anchor) = app.history_ui.last_clicked_idx {
                                let start = anchor.min(idx);
                                let end = anchor.max(idx).min(range_ids.len().saturating_sub(1));
                                if let Some(slice) = range_ids.get(start..=end) {
                                    for target_id in slice {
                                        app.history_ui.selected_ids.insert(target_id.clone());
                                    }
                                }
                            } else {
                                app.history_ui.selected_ids.insert(id_for_select.clone());
                            }
                        } else if app.history_ui.selected_ids.contains(&id_for_select) {
                            app.history_ui.selected_ids.remove(&id_for_select);
                        } else {
                            app.history_ui.selected_ids.insert(id_for_select.clone());
                        }
                        app.history_ui.last_clicked_idx = Some(idx);
                        cx.notify();
                    }))
                    .child(widgets::checkbox_box(is_selected))
                    .child(thumb_el)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(theme::SPACE_2)
                                    .min_w(px(0.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(theme::text_primary())
                                            .truncate()
                                            .child(entry.item.name),
                                    )
                                    .when(!entry.in_library, |el| {
                                        el.child(widgets::badge(
                                            "已移出库",
                                            theme::accent_amber(),
                                            theme::accent_amber_soft(),
                                            Some(theme::border_amber()),
                                        ))
                                    })
                                    .when(entry.times > 0, |el| {
                                        el.child(widgets::badge(
                                            format!("×{}", entry.times),
                                            theme::text_secondary(),
                                            theme::bg_control(),
                                            Some(theme::border_subtle()),
                                        ))
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .truncate()
                                    .child(path_display),
                            ),
                    );

                let preview_btn = widgets::button(
                    ("hist-preview", idx),
                    "预览",
                    ButtonVariant::Secondary,
                    ButtonSize::Xs,
                )
                .when(!entry.has_path, |el| el.opacity(0.4).cursor_default())
                .when(entry.has_path, |el| {
                    el.on_click(cx.listener(move |app, _, _, cx| {
                        app.open_lightbox(item_for_preview.clone(), cx);
                    }))
                });

                let reveal_btn = widgets::button(
                    ("hist-reveal", idx),
                    "打开目录",
                    ButtonVariant::Ghost,
                    ButtonSize::Xs,
                )
                .when(path_for_reveal.is_none(), |el| {
                    el.opacity(0.4).cursor_default()
                })
                .when_some(path_for_reveal, |el, path_str| {
                    el.on_click(cx.listener(move |app, _, _, cx| {
                        app.reveal_item_in_folder(&path_str, cx);
                    }))
                });

                let undraw_btn = widgets::button(
                    ("hist-undraw", idx),
                    "取消已画",
                    ButtonVariant::Warning,
                    ButtonSize::Xs,
                )
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.active_history_mut().remove(&id_for_undraw);
                    app.history_ui.selected_ids.remove(&id_for_undraw);
                    app.history_ui.last_clicked_idx = None;
                    app.schedule_data_save(cx);
                    cx.notify();
                }));

                div()
                    .id(("hist-row", idx))
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(theme::SPACE_3)
                    .px(theme::SPACE_3)
                    .py(theme::SPACE_2)
                    .rounded(theme::RADIUS_LG)
                    .border_1()
                    .when(is_selected, |el| {
                        el.bg(theme::accent_blue_soft())
                            .border_color(theme::border_blue())
                    })
                    .when(!is_selected, |el| {
                        el.bg(theme::bg_app())
                            .border_color(theme::border_subtle())
                            .hover(|h| h.border_color(theme::border_strong()))
                    })
                    .child(selectable_area)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(theme::SPACE_1)
                            .flex_shrink_0()
                            .child(preview_btn)
                            .child(reveal_btn)
                            .child(undraw_btn),
                    )
            }))
            .into_any_element()
    };

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(theme::SPACE_3)
        .child(toolbar)
        .child(widgets::divider_h())
        .child(list_content);

    let footer = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(theme::SPACE_2)
        .child(
            div()
                .text_xs()
                .text_color(theme::text_muted())
                .truncate()
                .child("点击或 Ctrl+点击切换勾选，Shift+点击范围连选；选中状态与素材库独立"),
        )
        .child(
            widgets::button(
                "history-close-btn",
                "关闭",
                ButtonVariant::Ghost,
                ButtonSize::Sm,
            )
            .on_click(cx.listener(|app, _, _, cx| {
                app.close_modal(cx);
            })),
        )
        .into_any_element();

    widgets::modal_shell(
        "history-manager-modal",
        px(900.0),
        px(660.0),
        "已画历史管理",
        Some(subtitle),
        close_x,
        body,
        Some(footer),
    )
}
