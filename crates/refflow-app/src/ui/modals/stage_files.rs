use std::collections::BTreeSet;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, StyledImage, Window, div, img, px,
};
use refflow_core::LibraryItem;

use crate::app_state::{ActiveModal, BrowserViewMode, LIBRARY_PAGE_SIZE, RefFlowApp};
use crate::ui::theme;
use crate::ui::widgets::{self, ButtonSize, ButtonVariant, ToastKind};

/// Renders the Stage-Specific Files Manager modal (Bug #4 fix: remove button in BOTH Flat and Folder views).
pub fn render_stage_files_modal(
    app: &mut RefFlowApp,
    stage_idx: usize,
    _window: &mut Window,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let Some(stage_files) = app
        .data
        .class_stages
        .get(stage_idx)
        .map(|s| s.stage_files.clone())
    else {
        return render_missing_stage_shell("modal-stage-files", "专属素材管理", cx);
    };

    let view_mode = app.stage_ui.view_mode;
    let current_folder = app.stage_ui.current_folder.clone();
    let total_count = stage_files.len();

    let toolbar = div()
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
                .flex_wrap()
                .gap(theme::SPACE_2)
                .child(
                    widgets::button(
                        "stage-files-import-imgs",
                        "导入图片至库+阶段",
                        ButtonVariant::Primary,
                        ButtonSize::Sm,
                    )
                    .on_click(cx.listener(move |app, _ev, _window, cx| {
                        app.prompt_pick_files(Some(stage_idx), cx);
                    })),
                )
                .child(
                    widgets::button(
                        "stage-files-import-dir",
                        "导入文件夹",
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                    )
                    .on_click(cx.listener(move |app, _ev, _window, cx| {
                        app.prompt_pick_folder(Some(stage_idx), cx);
                    })),
                )
                .child(
                    widgets::button(
                        "stage-files-open-picker",
                        "从全局库添加",
                        ButtonVariant::Purple,
                        ButtonSize::Sm,
                    )
                    .on_click(cx.listener(move |app, _ev, _window, cx| {
                        app.stage_ui.view_mode = BrowserViewMode::Flat;
                        app.stage_ui.current_folder = None;
                        app.stage_ui.page = 0;
                        app.open_modal(ActiveModal::StagePicker(stage_idx), cx);
                    })),
                )
                .child(
                    widgets::button(
                        "stage-files-sort-name",
                        "按名称排序",
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                    )
                    .when(total_count < 2, |el| el.opacity(0.45).cursor_default())
                    .when(total_count >= 2, |el| {
                        el.on_click(cx.listener(move |app, _ev, _window, cx| {
                            if let Some(stage) = app.data.class_stages.get_mut(stage_idx) {
                                stage.stage_files.sort_by(|a, b| {
                                    a.name
                                        .to_lowercase()
                                        .cmp(&b.name.to_lowercase())
                                        .then_with(|| a.name.cmp(&b.name))
                                });
                                app.schedule_data_save(cx);
                                app.show_toast("已按名称排序专属素材", ToastKind::Info, cx);
                            }
                        }))
                    }),
                )
                .child(
                    widgets::button(
                        "stage-files-clear",
                        "清空专属素材",
                        if total_count > 0 {
                            ButtonVariant::Danger
                        } else {
                            ButtonVariant::Secondary
                        },
                        ButtonSize::Sm,
                    )
                    .when(total_count == 0, |el| el.opacity(0.45).cursor_default())
                    .when(total_count > 0, |el| {
                        el.on_click(cx.listener(move |app, _ev, _window, cx| {
                            if let Some(stage) = app.data.class_stages.get_mut(stage_idx) {
                                stage.stage_files.clear();
                                app.stage_ui.current_folder = None;
                                app.schedule_data_save(cx);
                                app.show_toast(
                                    "已清空专属素材，练习时将使用全局库",
                                    ToastKind::Info,
                                    cx,
                                );
                            }
                        }))
                    }),
                ),
        )
        .child(render_view_mode_toggle("stage-files", view_mode, cx));

    let content: AnyElement = if total_count == 0 {
        widgets::empty_state(
            "□",
            "当前阶段暂无专属素材",
            "未设置专属素材时将自动使用全局库；点击上方按钮导入图片或从全局库挑选。",
        )
        .into_any_element()
    } else if view_mode == BrowserViewMode::Folder {
        if let Some(folder_name) = current_folder {
            let visible: Vec<(usize, LibraryItem)> = stage_files
                .into_iter()
                .enumerate()
                .filter(|(_, item)| item.group_name == folder_name)
                .collect();
            let visible_len = visible.len();

            let breadcrumb =
                render_folder_breadcrumb("stage-files-back-folders", &folder_name, visible_len, cx);
            let inner: AnyElement = if visible.is_empty() {
                widgets::empty_state(
                    "□",
                    "该文件夹已无专属素材",
                    "点击「全部文件夹」返回上一级查看其余素材。",
                )
                .into_any_element()
            } else {
                render_stage_file_grid(app, stage_idx, visible, false, cx)
            };

            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(theme::SPACE_3)
                .child(breadcrumb)
                .child(inner)
                .into_any_element()
        } else {
            let folders = RefFlowApp::collect_folders(&stage_files);
            render_stage_files_folder_grid(folders, cx)
        }
    } else {
        let visible: Vec<(usize, LibraryItem)> = stage_files.into_iter().enumerate().collect();
        render_stage_file_grid(app, stage_idx, visible, true, cx)
    };

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(theme::SPACE_4)
        .child(toolbar)
        .child(widgets::divider_h())
        .child(content);

    let close_btn = widgets::button(
        "stage-files-close",
        "✕",
        ButtonVariant::Ghost,
        ButtonSize::Sm,
    )
    .on_click(cx.listener(|app, _ev, _window, cx| {
        app.stage_ui.current_folder = None;
        app.stage_ui.page = 0;
        app.open_modal(ActiveModal::ClassEditor, cx);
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
                .text_xs()
                .text_color(theme::text_secondary())
                .child(if total_count == 0 {
                    "当前来源：使用全局素材库".to_string()
                } else {
                    format!(
                        "当前阶段共 {total_count} 张专属素材（移除仅作用于本阶段，不删除全局库与原文件）"
                    )
                }),
        )
        .child(
            widgets::button(
                "stage-files-back-editor",
                "返回阶段编辑",
                ButtonVariant::Primary,
                ButtonSize::Md,
            )
            .on_click(cx.listener(|app, _ev, _window, cx| {
                app.stage_ui.current_folder = None;
                app.stage_ui.page = 0;
                app.open_modal(ActiveModal::ClassEditor, cx);
            })),
        )
        .into_any_element();

    widgets::modal_shell(
        "modal-stage-files",
        px(980.0),
        px(780.0),
        format!("阶段 {} 专属素材管理", stage_idx + 1),
        Some(SharedString::from(
            "支持调整专属播放顺序、预览大图或从本阶段移出素材（平铺与文件夹视图均可移除）",
        )),
        close_btn,
        body,
        Some(footer),
    )
}

/// Renders the Global Library Picker modal for adding/toggling items in a class stage.
pub fn render_stage_picker_modal(
    app: &mut RefFlowApp,
    stage_idx: usize,
    _window: &mut Window,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let Some(stage_ids) = app.data.class_stages.get(stage_idx).map(|s| {
        s.stage_files
            .iter()
            .map(|it| it.id.clone())
            .collect::<BTreeSet<String>>()
    }) else {
        return render_missing_stage_shell("modal-stage-picker", "从全局库挑选", cx);
    };

    let library = app.data.library.clone();
    let total_library = library.len();
    let selected_stage_count = stage_ids.len();
    let view_mode = app.stage_ui.view_mode;
    let current_folder = app.stage_ui.current_folder.clone();

    let in_folder_list = view_mode == BrowserViewMode::Folder && current_folder.is_none();

    let filtered: Vec<LibraryItem> = if let Some(ref folder_name) = current_folder
        && view_mode == BrowserViewMode::Folder
    {
        library
            .iter()
            .filter(|it| &it.group_name == folder_name)
            .cloned()
            .collect()
    } else {
        library.clone()
    };

    let total_filtered = filtered.len();
    let total_pages = total_filtered.div_ceil(LIBRARY_PAGE_SIZE).max(1);
    let current_page = app.stage_ui.page.min(total_pages.saturating_sub(1));
    let start = current_page.saturating_mul(LIBRARY_PAGE_SIZE);
    let end = start.saturating_add(LIBRARY_PAGE_SIZE).min(total_filtered);
    let page_items: Vec<LibraryItem> = if in_folder_list {
        Vec::new()
    } else {
        filtered.get(start..end).unwrap_or(&[]).to_vec()
    };
    let page_item_ids: Vec<String> = page_items.iter().map(|it| it.id.clone()).collect();
    let unadded_on_page = page_item_ids
        .iter()
        .filter(|id| !stage_ids.contains(*id))
        .count();

    let toolbar = div()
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
                .flex_wrap()
                .gap(theme::SPACE_2)
                .child(widgets::badge(
                    format!("全局库 {total_library} 张"),
                    theme::text_secondary(),
                    theme::bg_control(),
                    Some(theme::border_subtle()),
                ))
                .child(widgets::badge(
                    format!("本阶段已选 {selected_stage_count} 张"),
                    theme::accent_green(),
                    theme::accent_green_soft(),
                    Some(theme::border_green()),
                ))
                .when(!in_folder_list, |el| {
                    el.child(
                        widgets::button(
                            "stage-picker-select-page",
                            "全选当页加入",
                            ButtonVariant::Success,
                            ButtonSize::Sm,
                        )
                        .when(unadded_on_page == 0, |b| b.opacity(0.45).cursor_default())
                        .when(unadded_on_page > 0, |b| {
                            let ids = page_item_ids.clone();
                            b.on_click(cx.listener(move |app, _ev, _window, cx| {
                                let Some(stage) = app.data.class_stages.get_mut(stage_idx) else {
                                    return;
                                };
                                let mut existing: BTreeSet<String> =
                                    stage.stage_files.iter().map(|it| it.id.clone()).collect();
                                let mut added = 0usize;
                                for id in &ids {
                                    if !existing.contains(id)
                                        && let Some(item) =
                                            app.data.library.iter().find(|it| &it.id == id)
                                    {
                                        stage.stage_files.push(item.clone());
                                        existing.insert(id.clone());
                                        added += 1;
                                    }
                                }
                                if added > 0 {
                                    app.schedule_data_save(cx);
                                    app.show_toast(
                                        format!(
                                            "已将当页 {added} 张图片加入阶段 {}",
                                            stage_idx + 1
                                        ),
                                        ToastKind::Success,
                                        cx,
                                    );
                                }
                            }))
                        }),
                    )
                })
                .child(
                    widgets::button(
                        "stage-picker-clear",
                        "清空本阶段专属",
                        if selected_stage_count > 0 {
                            ButtonVariant::Danger
                        } else {
                            ButtonVariant::Secondary
                        },
                        ButtonSize::Sm,
                    )
                    .when(selected_stage_count == 0, |b| {
                        b.opacity(0.45).cursor_default()
                    })
                    .when(selected_stage_count > 0, |b| {
                        b.on_click(cx.listener(move |app, _ev, _window, cx| {
                            if let Some(stage) = app.data.class_stages.get_mut(stage_idx) {
                                stage.stage_files.clear();
                                app.schedule_data_save(cx);
                                app.show_toast(
                                    "已清空本阶段专属素材，将使用全局库",
                                    ToastKind::Info,
                                    cx,
                                );
                            }
                        }))
                    }),
                ),
        )
        .child(render_view_mode_toggle("stage-picker", view_mode, cx));

    let content: AnyElement = if total_library == 0 {
        widgets::empty_state(
            "□",
            "全局素材库为空",
            "请先返回专属素材管理点击「导入图片至库+阶段」，或在主界面导入参考图。",
        )
        .into_any_element()
    } else if in_folder_list {
        let folders = RefFlowApp::collect_folders(&library);
        render_picker_folder_grid(folders, &library, &stage_ids, cx)
    } else {
        let mut col = div().w_full().flex().flex_col().gap(theme::SPACE_3);
        if let Some(ref folder_name) = current_folder
            && view_mode == BrowserViewMode::Folder
        {
            col = col.child(render_folder_breadcrumb(
                "stage-picker-back-folders",
                folder_name,
                total_filtered,
                cx,
            ));
        }

        if page_items.is_empty() {
            col = col.child(widgets::empty_state(
                "□",
                "当前分类暂无图片",
                "点击「全部文件夹」返回其余分类。",
            ));
        } else {
            let show_folder_tag = view_mode == BrowserViewMode::Flat;
            let mut grid = div().w_full().grid().grid_cols(5).gap(theme::SPACE_3);
            for (offset, item) in page_items.into_iter().enumerate() {
                let is_added = stage_ids.contains(&item.id);
                let thumb = app.thumbnail_for(&item);
                let thumb_failed = app.is_thumb_failed(&item);
                let is_missing = app.is_item_missing(&item);
                let item_id = item.id.clone();

                grid = grid.child(render_picker_card(
                    start + offset,
                    &item,
                    thumb,
                    thumb_failed,
                    is_missing,
                    is_added,
                    show_folder_tag,
                    stage_idx,
                    item_id,
                    cx,
                ));
            }
            col = col.child(grid);
        }

        if total_pages > 1 {
            col = col.child(render_pagination_bar(
                "stage-picker",
                current_page,
                total_pages,
                total_filtered,
                cx,
            ));
        }

        col.into_any_element()
    };

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(theme::SPACE_4)
        .child(toolbar)
        .child(widgets::divider_h())
        .child(content);

    let close_btn = widgets::button(
        "stage-picker-close",
        "✕",
        ButtonVariant::Ghost,
        ButtonSize::Sm,
    )
    .on_click(cx.listener(|app, _ev, _window, cx| {
        app.stage_ui.current_folder = None;
        app.stage_ui.page = 0;
        app.open_modal(ActiveModal::ClassEditor, cx);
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
                .text_xs()
                .text_color(theme::text_secondary())
                .child(format!(
                    "点击卡片即可加入或移出阶段 {} 专属素材",
                    stage_idx + 1
                )),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(theme::SPACE_2)
                .child(
                    widgets::button(
                        "stage-picker-back-files",
                        "返回专属管理",
                        ButtonVariant::Secondary,
                        ButtonSize::Md,
                    )
                    .on_click(cx.listener(move |app, _ev, _window, cx| {
                        app.stage_ui.view_mode = BrowserViewMode::Flat;
                        app.stage_ui.current_folder = None;
                        app.stage_ui.page = 0;
                        app.open_modal(ActiveModal::StageFiles(stage_idx), cx);
                    })),
                )
                .child(
                    widgets::button(
                        "stage-picker-back-editor",
                        "返回阶段编辑",
                        ButtonVariant::Primary,
                        ButtonSize::Md,
                    )
                    .on_click(cx.listener(|app, _ev, _window, cx| {
                        app.stage_ui.current_folder = None;
                        app.stage_ui.page = 0;
                        app.open_modal(ActiveModal::ClassEditor, cx);
                    })),
                ),
        )
        .into_any_element();

    widgets::modal_shell(
        "modal-stage-picker",
        px(980.0),
        px(780.0),
        format!("从全局库挑选至阶段 {}", stage_idx + 1),
        Some(SharedString::from(
            "绿色边框与勾选表示已加入本阶段专属素材，每页展示 60 张",
        )),
        close_btn,
        body,
        Some(footer),
    )
}

/// Shared thumbnail grid for `StageFiles` in **both** Flat and Folder views (Bug #4 fix).
fn render_stage_file_grid(
    app: &mut RefFlowApp,
    stage_idx: usize,
    visible: Vec<(usize, LibraryItem)>,
    show_folder_tag: bool,
    cx: &mut Context<RefFlowApp>,
) -> AnyElement {
    let orig_indices: Vec<usize> = visible.iter().map(|(orig_idx, _)| *orig_idx).collect();

    let mut grid = div().w_full().grid().grid_cols(4).gap(theme::SPACE_3);

    for (pos, (orig_idx, item)) in visible.into_iter().enumerate() {
        let prev_orig = pos
            .checked_sub(1)
            .and_then(|p| orig_indices.get(p).copied());
        let next_orig = orig_indices.get(pos + 1).copied();
        let thumb = app.thumbnail_for(&item);
        let thumb_failed = app.is_thumb_failed(&item);
        let is_missing = app.is_item_missing(&item);

        let item_for_preview_thumb = item.clone();
        let item_for_preview_btn = item.clone();
        let item_id_for_remove = item.id.clone();

        let thumb_box = div()
            .id(("stage-file-thumb", orig_idx))
            .relative()
            .w_full()
            .h(px(136.0))
            .bg(theme::bg_canvas())
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .cursor_pointer()
            .hover(|h| h.opacity(0.92))
            .on_click(cx.listener(move |app, _ev, _window, cx| {
                app.open_lightbox(item_for_preview_thumb.clone(), cx);
            }))
            .child(render_thumb_media(thumb, thumb_failed, is_missing))
            .child(
                div()
                    .absolute()
                    .top(theme::SPACE_1)
                    .left(theme::SPACE_1)
                    .child(widgets::badge(
                        format!("#{}", orig_idx + 1),
                        theme::text_primary(),
                        theme::bg_hud_pill(),
                        Some(theme::border_subtle()),
                    )),
            )
            .when(is_missing, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(theme::SPACE_1)
                        .right(theme::SPACE_1)
                        .child(widgets::badge(
                            "丢失",
                            theme::accent_amber(),
                            theme::accent_amber_soft(),
                            Some(theme::border_amber()),
                        )),
                )
            });

        let move_left_btn = widgets::button(
            ("stage-file-left", orig_idx),
            "←",
            ButtonVariant::Secondary,
            ButtonSize::Xs,
        )
        .when(prev_orig.is_none(), |el| el.opacity(0.35).cursor_default())
        .when_some(prev_orig, |el, target_orig| {
            el.on_click(cx.listener(move |app, _ev, _window, cx| {
                swap_stage_files(app, stage_idx, orig_idx, target_orig, cx);
            }))
        });

        let move_right_btn = widgets::button(
            ("stage-file-right", orig_idx),
            "→",
            ButtonVariant::Secondary,
            ButtonSize::Xs,
        )
        .when(next_orig.is_none(), |el| el.opacity(0.35).cursor_default())
        .when_some(next_orig, |el, target_orig| {
            el.on_click(cx.listener(move |app, _ev, _window, cx| {
                swap_stage_files(app, stage_idx, orig_idx, target_orig, cx);
            }))
        });

        let preview_btn = widgets::button(
            ("stage-file-preview", orig_idx),
            "预览",
            ButtonVariant::Ghost,
            ButtonSize::Xs,
        )
        .on_click(cx.listener(move |app, _ev, _window, cx| {
            app.open_lightbox(item_for_preview_btn.clone(), cx);
        }));

        let remove_btn = widgets::button(
            ("stage-file-remove", orig_idx),
            "移除",
            ButtonVariant::Danger,
            ButtonSize::Xs,
        )
        .on_click(cx.listener(move |app, _ev, _window, cx| {
            remove_stage_file_only(app, stage_idx, orig_idx, &item_id_for_remove, cx);
        }));

        let card = div()
            .w_full()
            .flex()
            .flex_col()
            .rounded(theme::RADIUS_LG)
            .bg(theme::bg_elevated())
            .border_1()
            .border_color(if is_missing {
                theme::border_amber()
            } else {
                theme::border_subtle()
            })
            .overflow_hidden()
            .child(thumb_box)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(theme::SPACE_2)
                    .p(theme::SPACE_2)
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme::text_primary())
                                    .truncate()
                                    .child(item.name),
                            )
                            .when(show_folder_tag, |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_muted())
                                        .truncate()
                                        .child(item.group_name),
                                )
                            }),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(theme::SPACE_1)
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(theme::SPACE_1)
                                    .child(move_left_btn)
                                    .child(move_right_btn),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(theme::SPACE_1)
                                    .child(preview_btn)
                                    .child(remove_btn),
                            ),
                    ),
            );

        grid = grid.child(card);
    }

    grid.into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_picker_card(
    card_idx: usize,
    item: &LibraryItem,
    thumb: Option<std::sync::Arc<gpui::RenderImage>>,
    thumb_failed: bool,
    is_missing: bool,
    is_added: bool,
    show_folder_tag: bool,
    stage_idx: usize,
    item_id: String,
    cx: &mut Context<RefFlowApp>,
) -> AnyElement {
    div()
        .id(("stage-picker-card", card_idx))
        .w_full()
        .flex()
        .flex_col()
        .rounded(theme::RADIUS_LG)
        .overflow_hidden()
        .cursor_pointer()
        .border_1()
        .when(is_added, |el| {
            el.bg(theme::accent_green_soft())
                .border_color(theme::border_green())
        })
        .when(!is_added, |el| {
            el.bg(theme::bg_elevated())
                .border_color(theme::border_subtle())
                .hover(|h| h.border_color(theme::border_strong()))
        })
        .on_click(cx.listener(move |app, _ev, _window, cx| {
            toggle_stage_picker_item(app, stage_idx, &item_id, cx);
        }))
        .child(
            div()
                .relative()
                .w_full()
                .h(px(116.0))
                .bg(theme::bg_canvas())
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .child(render_thumb_media(thumb, thumb_failed, is_missing))
                .child(
                    div()
                        .absolute()
                        .top(theme::SPACE_1)
                        .left(theme::SPACE_1)
                        .child(widgets::checkbox_box(is_added)),
                )
                .when(is_added, |el| {
                    el.child(
                        div()
                            .absolute()
                            .top(theme::SPACE_1)
                            .right(theme::SPACE_1)
                            .child(widgets::badge(
                                "已加入",
                                theme::accent_green(),
                                theme::bg_hud_pill(),
                                Some(theme::border_green()),
                            )),
                    )
                })
                .when(!is_added && is_missing, |el| {
                    el.child(
                        div()
                            .absolute()
                            .top(theme::SPACE_1)
                            .right(theme::SPACE_1)
                            .child(widgets::badge(
                                "丢失",
                                theme::accent_amber(),
                                theme::accent_amber_soft(),
                                Some(theme::border_amber()),
                            )),
                    )
                }),
        )
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .p(theme::SPACE_2)
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if is_added {
                            theme::accent_green()
                        } else {
                            theme::text_primary()
                        })
                        .truncate()
                        .child(item.name.clone()),
                )
                .when(show_folder_tag, |el| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .truncate()
                            .child(item.group_name.clone()),
                    )
                }),
        )
        .into_any_element()
}

fn render_stage_files_folder_grid(
    folders: Vec<(String, usize)>,
    cx: &mut Context<RefFlowApp>,
) -> AnyElement {
    let mut grid = div().w_full().grid().grid_cols(4).gap(theme::SPACE_3);

    for (idx, (folder_name, count)) in folders.into_iter().enumerate() {
        let open_name = folder_name.clone();
        grid = grid.child(
            div()
                .id(("stage-files-folder", idx))
                .w_full()
                .flex()
                .flex_col()
                .gap(theme::SPACE_2)
                .p(theme::SPACE_4)
                .rounded(theme::RADIUS_XL)
                .bg(theme::bg_elevated())
                .border_1()
                .border_color(theme::border_subtle())
                .cursor_pointer()
                .hover(|h| h.border_color(theme::border_blue()).bg(theme::bg_control()))
                .on_click(cx.listener(move |app, _ev, _window, cx| {
                    app.stage_ui.current_folder = Some(open_name.clone());
                    app.stage_ui.page = 0;
                    cx.notify();
                }))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(render_folder_icon())
                        .child(widgets::badge(
                            format!("{count} 张"),
                            theme::text_secondary(),
                            theme::bg_app(),
                            Some(theme::border_subtle()),
                        )),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text_primary())
                        .truncate()
                        .child(folder_name),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child("点击打开文件夹"),
                ),
        );
    }

    grid.into_any_element()
}

fn render_picker_folder_grid(
    folders: Vec<(String, usize)>,
    library: &[LibraryItem],
    stage_ids: &BTreeSet<String>,
    cx: &mut Context<RefFlowApp>,
) -> AnyElement {
    let mut grid = div().w_full().grid().grid_cols(4).gap(theme::SPACE_3);

    for (idx, (folder_name, count)) in folders.into_iter().enumerate() {
        let added_in_folder = library
            .iter()
            .filter(|it| it.group_name == folder_name && stage_ids.contains(&it.id))
            .count();
        let open_name = folder_name.clone();

        grid = grid.child(
            div()
                .id(("stage-picker-folder", idx))
                .w_full()
                .flex()
                .flex_col()
                .gap(theme::SPACE_2)
                .p(theme::SPACE_4)
                .rounded(theme::RADIUS_XL)
                .bg(theme::bg_elevated())
                .border_1()
                .border_color(if added_in_folder > 0 {
                    theme::border_green()
                } else {
                    theme::border_subtle()
                })
                .cursor_pointer()
                .hover(|h| h.border_color(theme::border_blue()).bg(theme::bg_control()))
                .on_click(cx.listener(move |app, _ev, _window, cx| {
                    app.stage_ui.current_folder = Some(open_name.clone());
                    app.stage_ui.page = 0;
                    cx.notify();
                }))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(render_folder_icon())
                        .child(if added_in_folder > 0 {
                            widgets::badge(
                                format!("已选 {added_in_folder}/{count}"),
                                theme::accent_green(),
                                theme::accent_green_soft(),
                                Some(theme::border_green()),
                            )
                        } else {
                            widgets::badge(
                                format!("{count} 张"),
                                theme::text_secondary(),
                                theme::bg_app(),
                                Some(theme::border_subtle()),
                            )
                        }),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text_primary())
                        .truncate()
                        .child(folder_name),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::text_muted())
                        .child("点击浏览并挑选"),
                ),
        );
    }

    grid.into_any_element()
}

fn render_folder_icon() -> AnyElement {
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .w(px(14.0))
                .h(px(4.0))
                .rounded(px(2.0))
                .bg(theme::accent_blue()),
        )
        .child(
            div()
                .w(px(28.0))
                .h(px(18.0))
                .rounded(theme::RADIUS_SM)
                .bg(theme::accent_blue_soft())
                .border_1()
                .border_color(theme::border_blue()),
        )
        .into_any_element()
}

fn render_folder_breadcrumb(
    back_btn_id: &'static str,
    folder_name: &str,
    item_count: usize,
    cx: &mut Context<RefFlowApp>,
) -> AnyElement {
    div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(theme::SPACE_2)
        .child(
            widgets::button(
                back_btn_id,
                "← 全部文件夹",
                ButtonVariant::Secondary,
                ButtonSize::Xs,
            )
            .on_click(cx.listener(|app, _ev, _window, cx| {
                app.stage_ui.current_folder = None;
                app.stage_ui.page = 0;
                cx.notify();
            })),
        )
        .child(div().text_xs().text_color(theme::text_muted()).child("›"))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::text_primary())
                .truncate()
                .child(folder_name.to_string()),
        )
        .child(widgets::badge(
            format!("{item_count} 张"),
            theme::text_secondary(),
            theme::bg_control(),
            Some(theme::border_subtle()),
        ))
        .into_any_element()
}

fn render_view_mode_toggle(
    id_prefix: &'static str,
    view_mode: BrowserViewMode,
    cx: &mut Context<RefFlowApp>,
) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(theme::SPACE_1)
        .p(px(2.0))
        .rounded(theme::RADIUS_MD)
        .bg(theme::bg_app())
        .border_1()
        .border_color(theme::border_subtle())
        .child(
            widgets::button(
                format!("{id_prefix}-view-flat"),
                "平铺",
                if view_mode == BrowserViewMode::Flat {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Ghost
                },
                ButtonSize::Xs,
            )
            .on_click(cx.listener(|app, _ev, _window, cx| {
                app.stage_ui.view_mode = BrowserViewMode::Flat;
                app.stage_ui.current_folder = None;
                app.stage_ui.page = 0;
                cx.notify();
            })),
        )
        .child(
            widgets::button(
                format!("{id_prefix}-view-folder"),
                "文件夹",
                if view_mode == BrowserViewMode::Folder {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Ghost
                },
                ButtonSize::Xs,
            )
            .on_click(cx.listener(|app, _ev, _window, cx| {
                app.stage_ui.view_mode = BrowserViewMode::Folder;
                app.stage_ui.current_folder = None;
                app.stage_ui.page = 0;
                cx.notify();
            })),
        )
        .into_any_element()
}

fn render_pagination_bar(
    id_prefix: &'static str,
    current_page: usize,
    total_pages: usize,
    total_items: usize,
    cx: &mut Context<RefFlowApp>,
) -> AnyElement {
    let has_prev = current_page > 0;
    let has_next = current_page + 1 < total_pages;

    div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(theme::SPACE_3)
        .pt(theme::SPACE_2)
        .child(
            widgets::button(
                format!("{id_prefix}-prev-page"),
                "← 上一页",
                ButtonVariant::Secondary,
                ButtonSize::Sm,
            )
            .when(!has_prev, |el| el.opacity(0.45).cursor_default())
            .when(has_prev, |el| {
                el.on_click(cx.listener(move |app, _ev, _window, cx| {
                    app.stage_ui.page = current_page.saturating_sub(1);
                    cx.notify();
                }))
            }),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme::text_secondary())
                .child(format!(
                    "第 {} / {} 页（共 {} 张）",
                    current_page + 1,
                    total_pages,
                    total_items
                )),
        )
        .child(
            widgets::button(
                format!("{id_prefix}-next-page"),
                "下一页 →",
                ButtonVariant::Secondary,
                ButtonSize::Sm,
            )
            .when(!has_next, |el| el.opacity(0.45).cursor_default())
            .when(has_next, |el| {
                el.on_click(cx.listener(move |app, _ev, _window, cx| {
                    app.stage_ui.page = (current_page + 1).min(total_pages.saturating_sub(1));
                    cx.notify();
                }))
            }),
        )
        .into_any_element()
}

fn render_thumb_media(
    thumb: Option<std::sync::Arc<gpui::RenderImage>>,
    thumb_failed: bool,
    is_missing: bool,
) -> AnyElement {
    if let Some(image) = thumb {
        img(image)
            .w_full()
            .h_full()
            .object_fit(ObjectFit::Contain)
            .into_any_element()
    } else if is_missing {
        div()
            .text_xs()
            .text_color(theme::accent_amber())
            .child("文件丢失")
            .into_any_element()
    } else if thumb_failed {
        div()
            .text_xs()
            .text_color(theme::text_muted())
            .child("无法解码")
            .into_any_element()
    } else {
        div()
            .text_xs()
            .text_color(theme::text_muted())
            .child("加载中...")
            .into_any_element()
    }
}

fn render_missing_stage_shell(
    id: &'static str,
    title: &'static str,
    cx: &mut Context<RefFlowApp>,
) -> gpui::Div {
    let close_btn = widgets::button(
        format!("{id}-missing-close"),
        "✕",
        ButtonVariant::Ghost,
        ButtonSize::Sm,
    )
    .on_click(cx.listener(|app, _ev, _window, cx| {
        app.open_modal(ActiveModal::ClassEditor, cx);
    }));

    let footer: AnyElement = widgets::button(
        format!("{id}-missing-back"),
        "返回阶段编辑",
        ButtonVariant::Primary,
        ButtonSize::Md,
    )
    .on_click(cx.listener(|app, _ev, _window, cx| {
        app.open_modal(ActiveModal::ClassEditor, cx);
    }))
    .into_any_element();

    widgets::modal_shell(
        id,
        px(560.0),
        px(360.0),
        title,
        None,
        close_btn,
        widgets::empty_state(
            "!",
            "未找到对应课堂阶段",
            "该阶段可能已被删除，请返回阶段编辑重试。",
        ),
        Some(footer),
    )
}

fn swap_stage_files(
    app: &mut RefFlowApp,
    stage_idx: usize,
    from_idx: usize,
    to_idx: usize,
    cx: &mut Context<RefFlowApp>,
) {
    if from_idx == to_idx {
        return;
    }
    if let Some(stage) = app.data.class_stages.get_mut(stage_idx)
        && from_idx < stage.stage_files.len()
        && to_idx < stage.stage_files.len()
    {
        stage.stage_files.swap(from_idx, to_idx);
        app.schedule_data_save(cx);
        cx.notify();
    }
}

fn remove_stage_file_only(
    app: &mut RefFlowApp,
    stage_idx: usize,
    orig_idx: usize,
    item_id: &str,
    cx: &mut Context<RefFlowApp>,
) {
    if let Some(stage) = app.data.class_stages.get_mut(stage_idx) {
        if stage
            .stage_files
            .get(orig_idx)
            .is_some_and(|it| it.id == item_id)
        {
            stage.stage_files.remove(orig_idx);
        } else if let Some(pos) = stage.stage_files.iter().position(|it| it.id == item_id) {
            stage.stage_files.remove(pos);
        } else {
            return;
        }
        if let Some(folder) = app.stage_ui.current_folder.clone()
            && !stage.stage_files.iter().any(|it| it.group_name == folder)
        {
            app.stage_ui.current_folder = None;
        }
        app.schedule_data_save(cx);
        cx.notify();
    }
}

fn toggle_stage_picker_item(
    app: &mut RefFlowApp,
    stage_idx: usize,
    item_id: &str,
    cx: &mut Context<RefFlowApp>,
) {
    if let Some(stage) = app.data.class_stages.get_mut(stage_idx) {
        if stage.stage_files.iter().any(|it| it.id == item_id) {
            stage.stage_files.retain(|it| it.id != item_id);
        } else if let Some(item) = app.data.library.iter().find(|it| it.id == item_id) {
            stage.stage_files.push(item.clone());
        } else {
            return;
        }
        app.schedule_data_save(cx);
        cx.notify();
    }
}
