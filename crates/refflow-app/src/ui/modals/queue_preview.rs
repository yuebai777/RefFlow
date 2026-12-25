use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    Context, CursorStyle, Div, ElementId, FontWeight, Hsla, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, RenderImage, SharedString, Stateful, StatefulInteractiveElement,
    Styled, StyledImage, Window, div, img, px,
};
use refflow_core::{
    INFINITE_DURATION_SECS, LibraryItem, SessionItem, find_drawn_indices, format_mm_ss,
};

use crate::app_state::RefFlowApp;
use crate::ui::theme;
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

const PICKER_PAGE_SIZE: usize = 12;
const PICKER_COLS: usize = 3;
const ROW_THUMB_SIZE: f32 = 48.0;
const PICKER_THUMB_SIZE: f32 = 40.0;

struct QueueRowData {
    idx: usize,
    item: SessionItem,
    is_drawn: bool,
    is_missing: bool,
    can_move_up: bool,
    can_move_down: bool,
}

struct PickerItemData {
    global_idx: usize,
    item: LibraryItem,
    is_drawn: bool,
    is_missing: bool,
}

fn stage_badge_style(stage_idx: usize) -> (Hsla, Hsla, Hsla) {
    match stage_idx % 4 {
        1 => (
            theme::accent_blue(),
            theme::accent_blue_soft(),
            theme::border_blue(),
        ),
        2 => (
            theme::accent_purple(),
            theme::accent_purple_soft(),
            theme::border_purple(),
        ),
        3 => (
            theme::accent_green(),
            theme::accent_green_soft(),
            theme::border_green(),
        ),
        _ => (
            theme::accent_amber(),
            theme::accent_amber_soft(),
            theme::border_amber(),
        ),
    }
}

fn format_total_duration(items: &[QueueRowData]) -> SharedString {
    if items
        .iter()
        .any(|row| row.item.duration >= INFINITE_DURATION_SECS)
    {
        return SharedString::from("∞");
    }
    let total_secs = items
        .iter()
        .fold(0u32, |acc, row| acc.saturating_add(row.item.duration));
    SharedString::from(format_mm_ss(total_secs))
}

fn render_thumb_box(
    thumb: Option<Arc<RenderImage>>,
    failed: bool,
    missing: bool,
    size: f32,
) -> Div {
    let border = if missing || failed {
        theme::border_amber()
    } else {
        theme::border_subtle()
    };

    let base = div()
        .w(px(size))
        .h(px(size))
        .flex_shrink_0()
        .rounded(theme::RADIUS_MD)
        .overflow_hidden()
        .bg(theme::bg_app())
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .justify_center();

    if let Some(image) = thumb {
        base.child(
            img(image)
                .w(px(size))
                .h(px(size))
                .object_fit(ObjectFit::Cover),
        )
    } else if missing || failed {
        base.text_xs()
            .font_weight(FontWeight::BOLD)
            .text_color(theme::accent_amber())
            .child("!")
    } else {
        base.text_xs().text_color(theme::text_muted()).child("图")
    }
}

fn disabled_button_visual(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    size: ButtonSize,
) -> Stateful<Div> {
    let base = div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .whitespace_nowrap()
        .font_weight(FontWeight::MEDIUM)
        .bg(theme::bg_app())
        .border_1()
        .border_color(theme::border_subtle())
        .text_color(theme::text_muted())
        .opacity(0.45)
        .cursor(CursorStyle::Arrow);

    let sized = match size {
        ButtonSize::Xs => base
            .h(px(24.0))
            .px(px(8.0))
            .rounded(theme::RADIUS_SM)
            .text_xs(),
        ButtonSize::Sm => base
            .h(px(28.0))
            .px(px(10.0))
            .rounded(theme::RADIUS_MD)
            .text_xs(),
        ButtonSize::Md => base
            .h(px(34.0))
            .px(px(14.0))
            .rounded(theme::RADIUS_LG)
            .text_sm(),
        ButtonSize::Lg => base
            .h(px(42.0))
            .px(theme::SPACE_5)
            .rounded(theme::RADIUS_LG)
            .text_base(),
    };

    sized.child(label.into())
}

fn reorder_button(id: (&'static str, usize), label: &'static str, enabled: bool) -> Stateful<Div> {
    let base = div()
        .id(id)
        .w(px(26.0))
        .h(px(24.0))
        .rounded(theme::RADIUS_SM)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .border_1()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .child(label);

    if enabled {
        base.bg(theme::bg_control())
            .border_color(theme::border_strong())
            .text_color(theme::text_primary())
            .cursor_pointer()
            .hover(|h| h.bg(theme::bg_control_hover()))
            .active(|a| a.opacity(0.85))
    } else {
        base.bg(theme::bg_app())
            .border_color(theme::border_subtle())
            .text_color(theme::text_muted())
            .opacity(0.35)
            .cursor(CursorStyle::Arrow)
    }
}

fn render_picker_panel(
    library_len: usize,
    page: usize,
    total_pages: usize,
    max_page: usize,
    picker_items: Vec<PickerItemData>,
    app: &mut RefFlowApp,
    cx: &mut Context<RefFlowApp>,
) -> Div {
    let header = div()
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
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text_primary())
                        .child("从素材库选择添加"),
                )
                .child(widgets::badge(
                    format!("{library_len} 张"),
                    theme::text_secondary(),
                    theme::bg_control(),
                    Some(theme::border_subtle()),
                )),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(theme::SPACE_2)
                .when(library_len > PICKER_PAGE_SIZE, |el| {
                    let prev_btn = if page > 0 {
                        widgets::button(
                            "queue-picker-prev",
                            "上一页",
                            ButtonVariant::Secondary,
                            ButtonSize::Xs,
                        )
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.queue_ui.picker_page = page.saturating_sub(1);
                            cx.notify();
                        }))
                    } else {
                        disabled_button_visual("queue-picker-prev", "上一页", ButtonSize::Xs)
                    };

                    let next_btn = if page < max_page {
                        widgets::button(
                            "queue-picker-next",
                            "下一页",
                            ButtonVariant::Secondary,
                            ButtonSize::Xs,
                        )
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.queue_ui.picker_page = page.saturating_add(1).min(max_page);
                            cx.notify();
                        }))
                    } else {
                        disabled_button_visual("queue-picker-next", "下一页", ButtonSize::Xs)
                    };

                    el.child(prev_btn)
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_secondary())
                                .child(format!("{} / {}", page + 1, total_pages)),
                        )
                        .child(next_btn)
                })
                .child(
                    widgets::button(
                        "queue-picker-collapse",
                        "收起",
                        ButtonVariant::Ghost,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.queue_ui.add_picker_open = false;
                        cx.notify();
                    })),
                ),
        );

    let mut panel = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(theme::SPACE_3)
        .p(theme::SPACE_3)
        .rounded(theme::RADIUS_LG)
        .bg(theme::bg_elevated())
        .border_1()
        .border_color(theme::border_blue())
        .child(header);

    if picker_items.is_empty() {
        return panel.child(
            div()
                .w_full()
                .py(theme::SPACE_4)
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(theme::text_muted())
                .child("素材库为空，请先导入参考图片。"),
        );
    }

    let mut grid = div().w_full().flex().flex_col().gap(theme::SPACE_2);
    for chunk in picker_items.chunks(PICKER_COLS) {
        let mut row = div()
            .w_full()
            .flex()
            .flex_row()
            .items_stretch()
            .gap(theme::SPACE_2);

        for entry in chunk {
            let thumb = app.thumbnail_for(&entry.item);
            let failed = app.is_thumb_failed(&entry.item);
            let item_for_add = entry.item.clone();
            let name = SharedString::from(entry.item.name.clone());

            let card = div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(theme::SPACE_2)
                .p(theme::SPACE_2)
                .rounded(theme::RADIUS_MD)
                .bg(theme::bg_surface())
                .border_1()
                .border_color(theme::border_subtle())
                .child(render_thumb_box(
                    thumb,
                    failed,
                    entry.is_missing,
                    PICKER_THUMB_SIZE,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme::text_primary())
                                .truncate()
                                .child(name),
                        )
                        .when(entry.is_drawn || entry.is_missing, |el| {
                            el.child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(theme::SPACE_1)
                                    .when(entry.is_drawn, |row_el| {
                                        row_el.child(
                                            div()
                                                .text_xs()
                                                .text_color(theme::accent_green())
                                                .child("已画"),
                                        )
                                    })
                                    .when(entry.is_missing, |row_el| {
                                        row_el.child(
                                            div()
                                                .text_xs()
                                                .text_color(theme::accent_amber())
                                                .child("缺失"),
                                        )
                                    }),
                            )
                        }),
                )
                .child(
                    widgets::button(
                        ("queue-picker-add", entry.global_idx),
                        "加入",
                        ButtonVariant::Primary,
                        ButtonSize::Xs,
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.queue_add_from_library(item_for_add.clone(), cx);
                    })),
                );

            row = row.child(card);
        }

        for _ in chunk.len()..PICKER_COLS {
            row = row.child(div().flex_1().min_w(px(0.0)));
        }
        grid = grid.child(row);
    }

    panel = panel.child(grid);
    panel
}

fn render_queue_row(row: QueueRowData, app: &mut RefFlowApp, cx: &mut Context<RefFlowApp>) -> Div {
    let idx = row.idx;
    let thumb = app.thumbnail_for(&row.item.file);
    let failed = app.is_thumb_failed(&row.item.file);
    let file_for_preview = row.item.file.clone();
    let filename = SharedString::from(row.item.file.name.clone());
    let group_name = if row.item.file.group_name.is_empty() {
        None
    } else {
        Some(SharedString::from(row.item.file.group_name.clone()))
    };
    let duration_text = SharedString::from(format_mm_ss(row.item.duration));

    let up_btn =
        reorder_button(("queue-up", idx), "↑", row.can_move_up).when(row.can_move_up, |btn| {
            let target = idx.saturating_sub(1);
            btn.on_click(cx.listener(move |app, _, _, cx| {
                app.queue_move_within_stage(idx, target, cx);
            }))
        });

    let down_btn = reorder_button(("queue-down", idx), "↓", row.can_move_down).when(
        row.can_move_down,
        |btn| {
            let target = idx.saturating_add(1);
            btn.on_click(cx.listener(move |app, _, _, cx| {
                app.queue_move_within_stage(idx, target, cx);
            }))
        },
    );

    let remove_btn = div()
        .id(("queue-remove", idx))
        .h(px(24.0))
        .px(px(8.0))
        .rounded(theme::RADIUS_SM)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .whitespace_nowrap()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::text_secondary())
        .cursor_pointer()
        .hover(|h| {
            h.bg(theme::danger_red_soft())
                .text_color(theme::danger_red())
        })
        .active(|a| a.opacity(0.85))
        .on_click(cx.listener(move |app, _, _, cx| {
            app.queue_remove(idx, cx);
        }))
        .child("移除");

    div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(theme::SPACE_3)
        .px(theme::SPACE_3)
        .py(theme::SPACE_2)
        .rounded(theme::RADIUS_LG)
        .bg(theme::bg_elevated())
        .border_1()
        .border_color(if row.is_drawn {
            theme::border_amber()
        } else {
            theme::border_subtle()
        })
        .child(
            div()
                .w(px(36.0))
                .flex_shrink_0()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::text_muted())
                .child(format!("#{}", idx + 1)),
        )
        .when_some(row.item.stage_index, |el, stage_idx| {
            let (fg, bg, border) = stage_badge_style(stage_idx);
            el.child(widgets::badge(
                format!("阶段 {stage_idx}"),
                fg,
                bg,
                Some(border),
            ))
        })
        .child(render_thumb_box(
            thumb,
            failed,
            row.is_missing,
            ROW_THUMB_SIZE,
        ))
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
                        .child(filename),
                )
                .when_some(group_name, |el, group| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .truncate()
                            .child(group),
                    )
                }),
        )
        .when(row.is_missing, |el| {
            el.child(widgets::badge(
                "缺失",
                theme::accent_amber(),
                theme::accent_amber_soft(),
                Some(theme::border_amber()),
            ))
        })
        .when(row.is_drawn, |el| {
            el.child(widgets::badge(
                "已画",
                theme::accent_green(),
                theme::accent_green_soft(),
                Some(theme::border_green()),
            ))
        })
        .child(widgets::badge(
            duration_text,
            theme::text_secondary(),
            theme::bg_control(),
            Some(theme::border_subtle()),
        ))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(theme::SPACE_1)
                .flex_shrink_0()
                .child(up_btn)
                .child(down_btn),
        )
        .child(
            widgets::button(
                ("queue-preview-item", idx),
                "预览",
                ButtonVariant::Secondary,
                ButtonSize::Xs,
            )
            .on_click(cx.listener(move |app, _, _, cx| {
                app.open_lightbox(file_for_preview.clone(), cx);
            })),
        )
        .child(remove_btn)
}

/// Renders the queue preview and adjustment modal (`ActiveModal::QueuePreview`).
pub fn render_queue_preview_modal(
    app: &mut RefFlowApp,
    window: &mut Window,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let is_class_mode = app.data.settings.is_class_mode;
    let add_picker_open = app.queue_ui.add_picker_open;
    let library_len = app.data.library.len();
    let total_pages = library_len.div_ceil(PICKER_PAGE_SIZE).max(1);
    let max_page = total_pages.saturating_sub(1);
    let picker_page = app.queue_ui.picker_page.min(max_page);

    let (queue_rows, drawn_count) = match app.pending_session_queue.as_deref() {
        Some(queue) => {
            let hist = app.active_history();
            let drawn_count = find_drawn_indices(queue, hist).len();
            let rows = queue
                .iter()
                .enumerate()
                .map(|(idx, item)| {
                    let is_drawn = hist.contains(&item.file.id);
                    let is_missing = app.is_item_missing(&item.file);
                    let can_move_up = idx > 0
                        && queue
                            .get(idx.saturating_sub(1))
                            .is_some_and(|prev| prev.stage_index == item.stage_index);
                    let can_move_down = queue
                        .get(idx.saturating_add(1))
                        .is_some_and(|next| next.stage_index == item.stage_index);
                    QueueRowData {
                        idx,
                        item: item.clone(),
                        is_drawn,
                        is_missing,
                        can_move_up,
                        can_move_down,
                    }
                })
                .collect::<Vec<_>>();
            (rows, drawn_count)
        }
        None => (Vec::new(), 0),
    };

    let picker_items = if add_picker_open {
        let start = picker_page.saturating_mul(PICKER_PAGE_SIZE);
        let end = start.saturating_add(PICKER_PAGE_SIZE).min(library_len);
        let hist = app.active_history();
        app.data
            .library
            .get(start..end)
            .unwrap_or(&[])
            .iter()
            .enumerate()
            .map(|(offset, item)| PickerItemData {
                global_idx: start + offset,
                item: item.clone(),
                is_drawn: hist.contains(&item.id),
                is_missing: app.is_item_missing(item),
            })
            .collect()
    } else {
        Vec::new()
    };

    let total_count = queue_rows.len();
    let total_duration = format_total_duration(&queue_rows);

    let viewport_h = f32::from(window.viewport_size().height);
    let max_height = px((viewport_h - 64.0).clamp(320.0, 760.0));

    let strip_btn = if drawn_count > 0 {
        widgets::button(
            "queue-strip-drawn-btn",
            "一键去除已画",
            ButtonVariant::Warning,
            ButtonSize::Sm,
        )
        .on_click(cx.listener(|app, _, _, cx| {
            app.queue_strip_drawn(cx);
        }))
    } else {
        disabled_button_visual("queue-strip-drawn-btn", "一键去除已画", ButtonSize::Sm)
    };

    let picker_toggle_variant = if add_picker_open {
        ButtonVariant::Primary
    } else {
        ButtonVariant::Secondary
    };

    let toolbar = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .flex_wrap()
        .gap(theme::SPACE_2)
        .pb(theme::SPACE_3)
        .border_b_1()
        .border_color(theme::border_subtle())
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .flex_wrap()
                .gap(theme::SPACE_2)
                .child(widgets::badge(
                    format!("{total_count} 张"),
                    theme::text_primary(),
                    theme::bg_control(),
                    Some(theme::border_strong()),
                ))
                .when(total_count > 0, |el| {
                    el.child(widgets::badge(
                        format!("预计 {total_duration}"),
                        theme::text_secondary(),
                        theme::bg_control(),
                        Some(theme::border_subtle()),
                    ))
                })
                .when(drawn_count > 0, |el| {
                    el.child(widgets::badge(
                        format!("含 {drawn_count} 张已画"),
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
                .flex_wrap()
                .gap(theme::SPACE_2)
                .child(
                    widgets::button(
                        "queue-regenerate-btn",
                        "重新生成",
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                    )
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.regenerate_queue_preview(cx);
                    })),
                )
                .child(strip_btn)
                .child(
                    widgets::button(
                        "queue-autocomplete-btn",
                        "自动补全",
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                    )
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.queue_autocomplete(cx);
                    })),
                )
                .child(
                    widgets::button(
                        "queue-toggle-picker-btn",
                        "从库加图",
                        picker_toggle_variant,
                        ButtonSize::Sm,
                    )
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.queue_ui.add_picker_open = !app.queue_ui.add_picker_open;
                        cx.notify();
                    })),
                ),
        );

    let mut body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(theme::SPACE_3)
        .child(toolbar);

    if add_picker_open {
        body = body.child(render_picker_panel(
            library_len,
            picker_page,
            total_pages,
            max_page,
            picker_items,
            app,
            cx,
        ));
    }

    if queue_rows.is_empty() {
        body = body.child(widgets::empty_state(
            "≡",
            "当前队列为空",
            "可点击「重新生成」、「自动补全」或「从库加图」补充参考图。",
        ));
    } else {
        let mut list = div().w_full().flex().flex_col().gap(theme::SPACE_2);
        for row in queue_rows {
            list = list.child(render_queue_row(row, app, cx));
        }
        body = body.child(list);
    }

    let footer_hint = if total_count > 0 && drawn_count == total_count {
        div()
            .text_xs()
            .text_color(theme::accent_amber())
            .child("全部图片均已画过，去除已画后队列将为空")
    } else if drawn_count > 0 {
        div()
            .text_xs()
            .text_color(theme::accent_amber())
            .child(format!("队列中包含 {drawn_count} 张已画过的参考图"))
    } else if is_class_mode {
        div()
            .text_xs()
            .text_color(theme::text_muted())
            .child("仅支持同一阶段内上下调整顺序")
    } else {
        div()
            .text_xs()
            .text_color(theme::text_muted())
            .child("可随时调整顺序、预览大图或移除条目")
    };

    let start_actions = if total_count == 0 {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(theme::SPACE_2)
            .child(disabled_button_visual(
                "queue-start-btn",
                "开始练习",
                ButtonSize::Md,
            ))
    } else if drawn_count > 0 {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(theme::SPACE_2)
            .child(
                widgets::button(
                    "queue-strip-and-start-btn",
                    "去除已画并开始",
                    ButtonVariant::Success,
                    ButtonSize::Md,
                )
                .on_click(cx.listener(|app, _, window, cx| {
                    app.start_from_pending_queue(true, window, cx);
                })),
            )
            .child(
                widgets::button(
                    "queue-start-include-btn",
                    "仍包含开始",
                    ButtonVariant::Primary,
                    ButtonSize::Md,
                )
                .on_click(cx.listener(|app, _, window, cx| {
                    app.start_from_pending_queue(false, window, cx);
                })),
            )
    } else {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(theme::SPACE_2)
            .child(
                widgets::button(
                    "queue-start-btn",
                    "开始练习",
                    ButtonVariant::Primary,
                    ButtonSize::Md,
                )
                .on_click(cx.listener(|app, _, window, cx| {
                    app.start_from_pending_queue(false, window, cx);
                })),
            )
    };

    let footer = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(theme::SPACE_3)
        .child(footer_hint)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(theme::SPACE_2)
                .child(
                    widgets::button(
                        "queue-cancel-btn",
                        "取消",
                        ButtonVariant::Ghost,
                        ButtonSize::Md,
                    )
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.close_modal(cx);
                    })),
                )
                .child(start_actions),
        );

    let close_btn = widgets::button(
        "queue-preview-close",
        "✕",
        ButtonVariant::Ghost,
        ButtonSize::Xs,
    )
    .on_click(cx.listener(|app, _, _, cx| {
        app.close_modal(cx);
    }));

    let subtitle = if is_class_mode {
        SharedString::from("课堂模式 · 仅支持同阶段内调整顺序")
    } else {
        SharedString::from("开始前可调整顺序、去除已画或补充参考图")
    };

    widgets::modal_shell(
        "queue-preview-modal",
        px(880.0),
        max_height,
        "练习队列预览与调整",
        Some(subtitle),
        close_btn,
        body,
        Some(footer.into_any_element()),
    )
}
