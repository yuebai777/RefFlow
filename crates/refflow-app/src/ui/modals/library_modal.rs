use std::collections::BTreeMap;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, AppContext, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, Render, RenderImage, SharedString, StatefulInteractiveElement,
    Styled, StyledImage, Window, div, img, px, rgba,
};
use refflow_core::{FileId, LibraryItem};

use crate::app_state::{BrowserViewMode, LIBRARY_PAGE_SIZE, RefFlowApp};
use crate::ui::theme;
use crate::ui::widgets::{self, ButtonSize, ButtonVariant, ToastKind};

const MODAL_MAX_WIDTH: f32 = 1060.0;
const MODAL_MAX_HEIGHT: f32 = 740.0;
const FOLDER_CARD_WIDTH: f32 = 240.0;
const THUMB_CARD_WIDTH: f32 = 190.0;
const THUMB_VIEWPORT_HEIGHT: f32 = 148.0;

/// Drag payload used for reordering cards in Flat view.
#[derive(Clone)]
struct DraggedLibraryItem {
    id: FileId,
    label: String,
    count: usize,
}

/// Floating ghost preview rendered under the pointer during a drag reorder.
struct LibraryDragPreview {
    label: String,
    count: usize,
}

impl Render for LibraryDragPreview {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let text = if self.count > 1 {
            format!("移动 {} 张图片", self.count)
        } else {
            self.label.clone()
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
            .border_color(theme::accent_blue())
            .shadow_lg()
            .max_w(px(260.0))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::accent_blue())
                    .child("⋮⋮"),
            )
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::text_primary())
                    .truncate()
                    .child(text),
            )
    }
}

/// Pre-computed per-card visual state so rendering does not hold borrows into `RefFlowApp`.
struct CardViewState {
    abs_idx: usize,
    is_flat: bool,
    is_selected: bool,
    is_drawn: bool,
    is_missing: bool,
    is_thumb_failed: bool,
    thumb: Option<Arc<RenderImage>>,
    drag_count: usize,
}

/// Returns the ordered `FileId` list matching the currently displayed Flat or Folder view.
fn visible_library_ids(app: &RefFlowApp) -> Vec<FileId> {
    match (app.library_ui.view_mode, &app.library_ui.current_folder) {
        (BrowserViewMode::Folder, Some(folder)) => app
            .data
            .library
            .iter()
            .filter(|item| item.group_name == *folder)
            .map(|item| item.id.clone())
            .collect(),
        _ => app
            .data
            .library
            .iter()
            .map(|item| item.id.clone())
            .collect(),
    }
}

fn handle_card_click(
    app: &mut RefFlowApp,
    item_id: &str,
    abs_idx: usize,
    event: &ClickEvent,
    cx: &mut Context<RefFlowApp>,
) {
    let mods = event.modifiers();
    let is_ctrl = mods.control || mods.platform;

    if mods.shift {
        if let Some(anchor) = app.library_ui.last_clicked_idx {
            let visible = visible_library_ids(app);
            if !visible.is_empty() {
                let last = visible.len() - 1;
                let a = anchor.min(last);
                let b = abs_idx.min(last);
                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                if !is_ctrl {
                    app.library_ui.selected_ids.clear();
                }
                for id in &visible[lo..=hi] {
                    app.library_ui.selected_ids.insert(id.clone());
                }
                cx.notify();
                return;
            }
        }
        app.library_ui.selected_ids.clear();
        app.library_ui.selected_ids.insert(item_id.to_string());
        app.library_ui.last_clicked_idx = Some(abs_idx);
    } else if is_ctrl {
        if !app.library_ui.selected_ids.remove(item_id) {
            app.library_ui.selected_ids.insert(item_id.to_string());
        }
        app.library_ui.last_clicked_idx = Some(abs_idx);
    } else if app.library_ui.selected_ids.len() == 1
        && app.library_ui.selected_ids.contains(item_id)
    {
        app.library_ui.selected_ids.clear();
        app.library_ui.last_clicked_idx = None;
    } else {
        app.library_ui.selected_ids.clear();
        app.library_ui.selected_ids.insert(item_id.to_string());
        app.library_ui.last_clicked_idx = Some(abs_idx);
    }
    cx.notify();
}

fn handle_checkbox_click(
    app: &mut RefFlowApp,
    item_id: &str,
    abs_idx: usize,
    cx: &mut Context<RefFlowApp>,
) {
    if !app.library_ui.selected_ids.remove(item_id) {
        app.library_ui.selected_ids.insert(item_id.to_string());
    }
    app.library_ui.last_clicked_idx = Some(abs_idx);
    cx.notify();
}

fn select_current_page(app: &mut RefFlowApp, cx: &mut Context<RefFlowApp>) {
    let visible = visible_library_ids(app);
    if visible.is_empty() {
        return;
    }
    let total_pages = visible.len().div_ceil(LIBRARY_PAGE_SIZE);
    let page = app.library_ui.page.min(total_pages.saturating_sub(1));
    let start = page.saturating_mul(LIBRARY_PAGE_SIZE);
    let end = (start + LIBRARY_PAGE_SIZE).min(visible.len());
    for id in &visible[start..end] {
        app.library_ui.selected_ids.insert(id.clone());
    }
    cx.notify();
}

fn render_toolbar(
    view_mode: BrowserViewMode,
    current_folder: Option<&str>,
    is_folder_overview: bool,
    current_page_has_items: bool,
    cx: &mut Context<RefFlowApp>,
) -> AnyElement {
    let is_flat = matches!(view_mode, BrowserViewMode::Flat);

    let flat_btn = widgets::button(
        "lib-view-flat",
        "平铺视图",
        if is_flat {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Secondary
        },
        ButtonSize::Sm,
    )
    .on_click(cx.listener(|app, _, _, cx| {
        app.library_ui.view_mode = BrowserViewMode::Flat;
        app.library_ui.current_folder = None;
        app.library_ui.page = 0;
        app.library_ui.last_clicked_idx = None;
        app.library_ui.drag_source_id = None;
        app.library_ui.drag_over_id = None;
        cx.notify();
    }));

    let folder_btn = widgets::button(
        "lib-view-folder",
        "文件夹视图",
        if !is_flat {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Secondary
        },
        ButtonSize::Sm,
    )
    .on_click(cx.listener(|app, _, _, cx| {
        app.library_ui.view_mode = BrowserViewMode::Folder;
        app.library_ui.current_folder = None;
        app.library_ui.page = 0;
        app.library_ui.last_clicked_idx = None;
        app.library_ui.drag_source_id = None;
        app.library_ui.drag_over_id = None;
        cx.notify();
    }));

    let mut left_group = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(theme::SPACE_2)
        .min_w(px(0.0))
        .flex_1()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .p(px(2.0))
                .rounded(theme::RADIUS_MD)
                .bg(theme::bg_app())
                .border_1()
                .border_color(theme::border_subtle())
                .child(flat_btn)
                .child(folder_btn),
        );

    if !is_flat {
        if let Some(folder_name) = current_folder {
            left_group = left_group
                .child(widgets::divider_v(px(18.0)))
                .child(
                    widgets::button(
                        "lib-breadcrumb-root",
                        "全部文件夹",
                        ButtonVariant::Ghost,
                        ButtonSize::Sm,
                    )
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.library_ui.current_folder = None;
                        app.library_ui.page = 0;
                        app.library_ui.last_clicked_idx = None;
                        app.library_ui.drag_source_id = None;
                        app.library_ui.drag_over_id = None;
                        cx.notify();
                    })),
                )
                .child(div().text_xs().text_color(theme::text_muted()).child("/"))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text_primary())
                        .truncate()
                        .min_w(px(0.0))
                        .child(folder_name.to_string()),
                );
        } else {
            left_group = left_group.child(widgets::divider_v(px(18.0))).child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::text_secondary())
                    .child("全部文件夹"),
            );
        }
    }

    let mut right_group = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(theme::SPACE_2)
        .flex_shrink_0();

    if !is_folder_overview && current_page_has_items {
        right_group = right_group.child(
            widgets::button(
                "lib-select-page",
                "全选当页",
                ButtonVariant::Ghost,
                ButtonSize::Sm,
            )
            .on_click(cx.listener(|app, _, _, cx| {
                select_current_page(app, cx);
            })),
        );
    }

    right_group = right_group
        .child(
            widgets::button(
                "lib-add-files",
                "加图片",
                ButtonVariant::Secondary,
                ButtonSize::Sm,
            )
            .on_click(cx.listener(|app, _, _, cx| {
                app.prompt_pick_files(None, cx);
            })),
        )
        .child(
            widgets::button(
                "lib-add-folder",
                "加文件夹",
                ButtonVariant::Secondary,
                ButtonSize::Sm,
            )
            .on_click(cx.listener(|app, _, _, cx| {
                app.prompt_pick_folder(None, cx);
            })),
        );

    div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(theme::SPACE_3)
        .flex_shrink_0()
        .child(left_group)
        .child(right_group)
        .into_any_element()
}

fn render_batch_bar(
    selected_count: usize,
    is_flat: bool,
    cx: &mut Context<RefFlowApp>,
) -> AnyElement {
    let hint = if is_flat {
        "按住卡片拖拽可批量重排顺序 · Ctrl/Shift 多选"
    } else {
        "Ctrl/Shift 可多选跨项批量操作"
    };

    div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(theme::SPACE_3)
        .px(theme::SPACE_3)
        .py(theme::SPACE_2)
        .rounded(theme::RADIUS_LG)
        .bg(theme::accent_blue_soft())
        .border_1()
        .border_color(theme::border_blue())
        .flex_shrink_0()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(theme::SPACE_2)
                .child(widgets::badge(
                    format!("已选 {selected_count} 项"),
                    theme::accent_blue(),
                    theme::bg_elevated(),
                    Some(theme::border_blue()),
                ))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::text_secondary())
                        .child(hint),
                ),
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
                        "lib-batch-draw",
                        "标记已画",
                        ButtonVariant::Success,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.batch_set_library_drawn(true, cx);
                    })),
                )
                .child(
                    widgets::button(
                        "lib-batch-undraw",
                        "取消已画",
                        ButtonVariant::Secondary,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.batch_set_library_drawn(false, cx);
                    })),
                )
                .child(
                    widgets::button(
                        "lib-batch-remove",
                        "移出库",
                        ButtonVariant::Danger,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.batch_remove_library_selected(cx);
                    })),
                )
                .child(
                    widgets::button(
                        "lib-batch-clear",
                        "清空选择",
                        ButtonVariant::Ghost,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.library_ui.selected_ids.clear();
                        app.library_ui.last_clicked_idx = None;
                        cx.notify();
                    })),
                ),
        )
        .into_any_element()
}

fn render_folder_overview(
    folders: &[(String, usize)],
    drawn_by_folder: &BTreeMap<String, usize>,
    cx: &mut Context<RefFlowApp>,
) -> AnyElement {
    if folders.is_empty() {
        return widgets::empty_state(
            "📁",
            "素材库为空",
            "点击右上角「加图片」或「加文件夹」导入参考图",
        )
        .into_any_element();
    }

    let mut grid = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(theme::SPACE_3);

    for (folder_name, count) in folders {
        let count = *count;
        let drawn = drawn_by_folder.get(folder_name).copied().unwrap_or(0);
        #[allow(clippy::cast_precision_loss)]
        let ratio = if count == 0 {
            0.0
        } else {
            drawn as f32 / count as f32
        };
        let pct = drawn.saturating_mul(100).checked_div(count).unwrap_or(0);
        let complete = count > 0 && drawn >= count;
        let target_folder = folder_name.clone();
        let card_id = SharedString::from(format!("lib-folder-{folder_name}"));

        let card = div()
            .id(card_id)
            .w(px(FOLDER_CARD_WIDTH))
            .flex()
            .flex_col()
            .gap(theme::SPACE_3)
            .p(theme::SPACE_4)
            .rounded(theme::RADIUS_XL)
            .bg(theme::bg_app())
            .border_1()
            .border_color(if complete {
                theme::border_green()
            } else {
                theme::border_subtle()
            })
            .cursor_pointer()
            .hover(|h| {
                h.bg(theme::bg_elevated())
                    .border_color(theme::border_blue())
            })
            .active(|a| a.opacity(0.9))
            .on_click(cx.listener(move |app, _, _, cx| {
                app.library_ui.current_folder = Some(target_folder.clone());
                app.library_ui.page = 0;
                app.library_ui.last_clicked_idx = None;
                app.library_ui.drag_source_id = None;
                app.library_ui.drag_over_id = None;
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(theme::SPACE_3)
                    .min_w(px(0.0))
                    .child(
                        div()
                            .w(px(38.0))
                            .h(px(38.0))
                            .rounded(theme::RADIUS_LG)
                            .bg(theme::bg_surface())
                            .border_1()
                            .border_color(theme::border_strong())
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .text_base()
                            .child("📁"),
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
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme::text_primary())
                                    .truncate()
                                    .child(folder_name.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .child(format!("{count} 张参考图")),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .child(
                                div()
                                    .text_color(if complete {
                                        theme::accent_green()
                                    } else {
                                        theme::text_secondary()
                                    })
                                    .child(format!("{drawn} / {count} 已画")),
                            )
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if complete {
                                        theme::accent_green()
                                    } else {
                                        theme::text_muted()
                                    })
                                    .child(format!("{pct}%")),
                            ),
                    )
                    .child(widgets::progress_bar(
                        ratio,
                        if complete {
                            theme::accent_green()
                        } else {
                            theme::accent_blue()
                        },
                        px(4.0),
                    )),
            );

        grid = grid.child(card);
    }

    grid.into_any_element()
}

fn render_thumb_viewport(
    item: &LibraryItem,
    state: &CardViewState,
    cx: &mut Context<RefFlowApp>,
) -> AnyElement {
    let media_el: AnyElement = if let Some(render_img) = state.thumb.clone() {
        img(render_img)
            .w_full()
            .h_full()
            .object_fit(ObjectFit::Contain)
            .into_any_element()
    } else if state.is_thumb_failed {
        div()
            .w_full()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.0))
            .bg(theme::bg_app())
            .child(
                div()
                    .w(px(28.0))
                    .h(px(28.0))
                    .rounded(theme::RADIUS_PILL)
                    .bg(theme::danger_red_soft())
                    .border_1()
                    .border_color(theme::border_red())
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::danger_red())
                    .child("!"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme::text_muted())
                    .child("缩略图失败"),
            )
            .into_any_element()
    } else {
        div()
            .w_full()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.0))
            .bg(theme::bg_app())
            .child(div().text_sm().text_color(theme::text_muted()).child("···"))
            .child(
                div()
                    .text_xs()
                    .text_color(theme::text_muted())
                    .child("加载中"),
            )
            .into_any_element()
    };

    let chk_id = SharedString::from(format!("lib-chk-{}", item.id));
    let chk_item_id = item.id.clone();
    let abs_idx = state.abs_idx;
    let checkbox_overlay = div()
        .id(chk_id)
        .p(px(2.0))
        .rounded(theme::RADIUS_SM)
        .bg(rgba(0x09090bb8))
        .flex_shrink_0()
        .cursor_pointer()
        .on_click(cx.listener(move |app, _, _, cx| {
            cx.stop_propagation();
            handle_checkbox_click(app, &chk_item_id, abs_idx, cx);
        }))
        .child(widgets::checkbox_box(state.is_selected));

    let drawn_id = SharedString::from(format!("lib-drawn-{}", item.id));
    let drawn_item = item.clone();
    let is_drawn = state.is_drawn;
    let drawn_toggle = div()
        .id(drawn_id)
        .flex()
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .gap(px(4.0))
        .px(px(6.0))
        .py(px(2.0))
        .rounded(theme::RADIUS_PILL)
        .border_1()
        .cursor_pointer()
        .when(is_drawn, |el| {
            el.bg(rgba(0x052e16e0))
                .border_color(theme::border_green())
                .text_color(theme::accent_green())
                .hover(|h| h.bg(rgba(0x14532df0)))
        })
        .when(!is_drawn, |el| {
            el.bg(rgba(0x18181bd9))
                .border_color(theme::border_strong())
                .text_color(theme::text_muted())
                .hover(|h| {
                    h.border_color(theme::border_green())
                        .text_color(theme::text_primary())
                })
        })
        .on_click(cx.listener(move |app, _, _, cx| {
            cx.stop_propagation();
            app.toggle_drawn_for_item(&drawn_item, cx);
        }))
        .child(
            div()
                .w(px(6.0))
                .h(px(6.0))
                .rounded(theme::RADIUS_PILL)
                .bg(if is_drawn {
                    theme::accent_green()
                } else {
                    theme::text_muted()
                }),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .child(if is_drawn { "已画" } else { "未画" }),
        );

    let mut top_right = div().flex().flex_row().items_center().gap(px(4.0));

    if state.is_missing {
        top_right = top_right.child(widgets::badge(
            "丢失",
            theme::accent_amber(),
            rgba(0x271900e6).into(),
            Some(theme::border_amber()),
        ));
    }
    top_right = top_right.child(drawn_toggle);

    let top_row = div()
        .absolute()
        .top(px(6.0))
        .left(px(6.0))
        .right(px(6.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .child(checkbox_overlay)
        .child(top_right);

    let mut viewport = div()
        .w_full()
        .h(px(THUMB_VIEWPORT_HEIGHT))
        .relative()
        .overflow_hidden()
        .bg(theme::bg_canvas())
        .border_b_1()
        .border_color(theme::border_subtle())
        .child(media_el)
        .child(top_row);

    if state.is_flat {
        viewport = viewport.child(
            div()
                .absolute()
                .bottom(px(5.0))
                .left(px(6.0))
                .px(px(5.0))
                .py(px(1.0))
                .rounded(theme::RADIUS_SM)
                .bg(rgba(0x09090bc0))
                .border_1()
                .border_color(rgba(0xffffff1a))
                .text_xs()
                .text_color(theme::text_secondary())
                .child("⋮⋮"),
        );
    }

    viewport.into_any_element()
}

fn render_library_card(
    item: &LibraryItem,
    state: CardViewState,
    cx: &mut Context<RefFlowApp>,
) -> AnyElement {
    let card_id = SharedString::from(format!("lib-card-{}", item.id));
    let click_id = item.id.clone();
    let abs_idx = state.abs_idx;
    let is_selected = state.is_selected;
    let is_missing = state.is_missing;
    let is_flat = state.is_flat;

    let preview_item = item.clone();
    let reveal_path = item.path.clone();
    let remove_id = item.id.clone();

    let preview_btn = widgets::button(
        SharedString::from(format!("lib-prev-{}", item.id)),
        "预览",
        ButtonVariant::Ghost,
        ButtonSize::Xs,
    )
    .flex_1()
    .px(px(4.0))
    .on_click(cx.listener(move |app, _, _, cx| {
        cx.stop_propagation();
        app.open_lightbox(preview_item.clone(), cx);
    }));

    let dir_btn = widgets::button(
        SharedString::from(format!("lib-dir-{}", item.id)),
        "目录",
        ButtonVariant::Ghost,
        ButtonSize::Xs,
    )
    .flex_1()
    .px(px(4.0))
    .on_click(cx.listener(move |app, _, _, cx| {
        cx.stop_propagation();
        if let Some(path) = reveal_path.as_deref() {
            app.reveal_item_in_folder(path, cx);
        } else {
            app.show_toast("文件路径不存在", ToastKind::Warning, cx);
        }
    }));

    let remove_btn = widgets::button(
        SharedString::from(format!("lib-rm-{}", item.id)),
        "移除",
        ButtonVariant::Ghost,
        ButtonSize::Xs,
    )
    .flex_1()
    .px(px(4.0))
    .hover(|h| {
        h.bg(theme::danger_red_soft())
            .text_color(theme::danger_red())
    })
    .on_click(cx.listener(move |app, _, _, cx| {
        cx.stop_propagation();
        app.remove_single_library_item(&remove_id, cx);
    }));

    let viewport = render_thumb_viewport(item, &state, cx);

    let mut meta = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(1.0))
        .px(theme::SPACE_2)
        .pt(px(6.0))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::text_primary())
                .truncate()
                .child(item.name.clone()),
        );

    if is_flat {
        meta = meta.child(
            div()
                .text_xs()
                .text_color(theme::text_muted())
                .truncate()
                .child(item.group_name.clone()),
        );
    }

    let action_row = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .px(px(6.0))
        .pt(px(4.0))
        .pb(px(6.0))
        .child(preview_btn)
        .child(dir_btn)
        .child(remove_btn);

    let base_card = div()
        .id(card_id)
        .w(px(THUMB_CARD_WIDTH))
        .flex()
        .flex_col()
        .rounded(theme::RADIUS_LG)
        .overflow_hidden()
        .border_1()
        .cursor_pointer()
        .when(is_selected, |el| {
            el.bg(theme::accent_blue_soft())
                .border_color(theme::accent_blue())
        })
        .when(!is_selected, |el| {
            el.bg(theme::bg_app())
                .border_color(if is_missing {
                    theme::border_amber()
                } else {
                    theme::border_subtle()
                })
                .hover(|h| {
                    h.bg(theme::bg_elevated())
                        .border_color(theme::border_strong())
                })
        })
        .on_click(cx.listener(move |app, event: &ClickEvent, _, cx| {
            handle_card_click(app, &click_id, abs_idx, event, cx);
        }))
        .child(viewport)
        .child(meta)
        .child(action_row);

    if is_flat {
        let drag_id = item.id.clone();
        let drag_label = item.name.clone();
        let drag_count = state.drag_count;
        let drop_target_id = item.id.clone();

        base_card
            .on_drag(
                DraggedLibraryItem {
                    id: drag_id,
                    label: drag_label,
                    count: drag_count,
                },
                |payload, _offset, _window, cx| {
                    cx.new(|_| LibraryDragPreview {
                        label: payload.label.clone(),
                        count: payload.count,
                    })
                },
            )
            .drag_over::<DraggedLibraryItem>(|style, _payload, _window, _cx| {
                style
                    .border_color(theme::accent_blue())
                    .bg(theme::accent_blue_soft())
            })
            .on_drop::<DraggedLibraryItem>(cx.listener(
                move |app, dragged: &DraggedLibraryItem, _window, cx| {
                    app.library_ui.drag_source_id = None;
                    app.library_ui.drag_over_id = None;
                    app.reorder_library_item(&dragged.id, &drop_target_id, cx);
                },
            ))
            .into_any_element()
    } else {
        base_card.into_any_element()
    }
}

struct FooterState {
    is_folder_overview: bool,
    folders_count: usize,
    total_library_count: usize,
    total_filtered: usize,
    page_start: usize,
    page_end: usize,
    current_page: usize,
    total_pages: usize,
}

fn render_footer(state: FooterState, cx: &mut Context<RefFlowApp>) -> AnyElement {
    let summary_text = if state.is_folder_overview {
        format!(
            "共 {} 个文件夹 · {} 张素材",
            state.folders_count, state.total_library_count
        )
    } else if state.total_filtered == 0 {
        "共 0 张素材".to_string()
    } else {
        format!(
            "共 {} 张 · 第 {}–{} 张",
            state.total_filtered,
            state.page_start + 1,
            state.page_end
        )
    };

    let pagination = if !state.is_folder_overview && state.total_filtered > 0 {
        let can_prev = state.current_page > 0;
        let can_next = state.current_page + 1 < state.total_pages;
        let total_pages = state.total_pages;

        let prev_btn = widgets::button(
            "lib-page-prev",
            "上一页",
            ButtonVariant::Secondary,
            ButtonSize::Sm,
        )
        .when(!can_prev, |el| el.opacity(0.4).cursor_default())
        .on_click(cx.listener(|app, _, _, cx| {
            if app.library_ui.page > 0 {
                app.library_ui.page -= 1;
                cx.notify();
            }
        }));

        let next_btn = widgets::button(
            "lib-page-next",
            "下一页",
            ButtonVariant::Secondary,
            ButtonSize::Sm,
        )
        .when(!can_next, |el| el.opacity(0.4).cursor_default())
        .on_click(cx.listener(move |app, _, _, cx| {
            let max_page = total_pages.saturating_sub(1);
            if app.library_ui.page < max_page {
                app.library_ui.page += 1;
                cx.notify();
            }
        }));

        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(theme::SPACE_2)
            .child(prev_btn)
            .child(
                div()
                    .px(theme::SPACE_2)
                    .text_xs()
                    .text_color(theme::text_secondary())
                    .child(format!(
                        "第 {} / {} 页",
                        state.current_page + 1,
                        total_pages
                    )),
            )
            .child(next_btn)
            .into_any_element()
    } else {
        div().into_any_element()
    };

    div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(theme::SPACE_3)
        .child(
            div()
                .text_xs()
                .text_color(theme::text_muted())
                .child(summary_text),
        )
        .child(pagination)
        .child(
            widgets::button(
                "lib-close-footer",
                "关闭",
                ButtonVariant::Secondary,
                ButtonSize::Sm,
            )
            .on_click(cx.listener(|app, _, _, cx| {
                app.close_modal(cx);
            })),
        )
        .into_any_element()
}

/// Renders the Global Library Manager modal (M3.4).
pub fn render_library_modal(
    app: &mut RefFlowApp,
    _window: &mut Window,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let total_library_count = app.data.library.len();
    let folders = RefFlowApp::collect_folders(&app.data.library);

    let mut drawn_by_folder: BTreeMap<String, usize> = BTreeMap::new();
    let mut drawn_total = 0usize;
    {
        let history = app.active_history();
        for item in &app.data.library {
            if history.contains(&item.id) {
                drawn_total += 1;
                *drawn_by_folder.entry(item.group_name.clone()).or_insert(0) += 1;
            }
        }
    }

    let view_mode = app.library_ui.view_mode;
    let current_folder = app.library_ui.current_folder.clone();
    let is_flat = matches!(view_mode, BrowserViewMode::Flat);
    let is_folder_overview =
        matches!(view_mode, BrowserViewMode::Folder) && current_folder.is_none();
    let selected_count = app.library_ui.selected_ids.len();

    let filtered_items: Vec<LibraryItem> = match (view_mode, current_folder.as_deref()) {
        (BrowserViewMode::Folder, None) => Vec::new(),
        (BrowserViewMode::Folder, Some(folder)) => app
            .data
            .library
            .iter()
            .filter(|item| item.group_name == folder)
            .cloned()
            .collect(),
        (BrowserViewMode::Flat, _) => app.data.library.clone(),
    };

    let total_filtered = filtered_items.len();
    let total_pages = if total_filtered == 0 {
        1
    } else {
        total_filtered.div_ceil(LIBRARY_PAGE_SIZE)
    };
    let max_page = total_pages.saturating_sub(1);
    if app.library_ui.page > max_page {
        app.library_ui.page = max_page;
    }
    let current_page = app.library_ui.page;
    let page_start = current_page.saturating_mul(LIBRARY_PAGE_SIZE);
    let page_end = (page_start + LIBRARY_PAGE_SIZE).min(total_filtered);
    let page_items: &[LibraryItem] = if page_start < page_end {
        &filtered_items[page_start..page_end]
    } else {
        &[]
    };

    let toolbar = render_toolbar(
        view_mode,
        current_folder.as_deref(),
        is_folder_overview,
        !page_items.is_empty(),
        cx,
    );

    let main_content: AnyElement = if is_folder_overview {
        render_folder_overview(&folders, &drawn_by_folder, cx)
    } else if page_items.is_empty() {
        let (icon, title, hint) = if current_folder.is_some() {
            (
                "📁",
                "当前文件夹为空",
                "素材可能已被移出，可点击「全部文件夹」返回",
            )
        } else {
            (
                "🖼",
                "素材库为空",
                "点击上方「加图片」或「加文件夹」导入参考图",
            )
        };
        widgets::empty_state(icon, title, hint).into_any_element()
    } else {
        let mut grid = div()
            .w_full()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(theme::SPACE_3);

        for (local_idx, item) in page_items.iter().enumerate() {
            let abs_idx = page_start + local_idx;
            let is_selected = app.library_ui.selected_ids.contains(&item.id);
            let is_drawn = app.active_history().contains(&item.id);
            let is_missing = app.is_item_missing(item);
            let is_thumb_failed = app.is_thumb_failed(item);
            let thumb = app.thumbnail_for(item);
            let drag_count = if is_selected { selected_count } else { 1 };
            let card = render_library_card(
                item,
                CardViewState {
                    abs_idx,
                    is_flat,
                    is_selected,
                    is_drawn,
                    is_missing,
                    is_thumb_failed,
                    thumb,
                    drag_count,
                },
                cx,
            );
            grid = grid.child(card);
        }

        grid.into_any_element()
    };

    let mut body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(theme::SPACE_3)
        .child(toolbar);

    if selected_count > 0 {
        body = body.child(render_batch_bar(selected_count, is_flat, cx));
    }
    body = body.child(main_content);

    let subtitle = if let Some(folder) = current_folder.as_deref() {
        let f_drawn = drawn_by_folder.get(folder).copied().unwrap_or(0);
        format!("{folder} · 共 {total_filtered} 张 · 已画 {f_drawn} 张")
    } else {
        format!(
            "共 {total_library_count} 张 · {} 个文件夹 · 已画 {drawn_total} 张",
            folders.len()
        )
    };

    let close_btn = widgets::button("lib-close-top", "✕", ButtonVariant::Ghost, ButtonSize::Sm)
        .on_click(cx.listener(|app, _, _, cx| {
            app.close_modal(cx);
        }));

    let footer = render_footer(
        FooterState {
            is_folder_overview,
            folders_count: folders.len(),
            total_library_count,
            total_filtered,
            page_start,
            page_end,
            current_page,
            total_pages,
        },
        cx,
    );

    widgets::modal_shell(
        "library-modal",
        px(MODAL_MAX_WIDTH),
        px(MODAL_MAX_HEIGHT),
        "全局素材库",
        Some(SharedString::from(subtitle)),
        close_btn,
        body,
        Some(footer),
    )
}
