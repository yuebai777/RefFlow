use std::sync::Arc;

use gpui::{
    Context, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement, RenderImage,
    SharedString, StatefulInteractiveElement, Styled, StyledImage, Window, div, img, px,
};
use refflow_core::{
    LibraryItem, compute_folder_progress, compute_summary, format_duration_human,
    recent_practice_items,
};

use crate::app_state::{RefFlowApp, TextInputTarget};
use crate::platform;
use crate::ui::theme;
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

const MAX_RECENT_ITEMS: usize = 80;

struct RecentRowData {
    id: String,
    name: String,
    folder: String,
    in_library: bool,
    times: u32,
    rating: u8,
    note: String,
    thumb: Option<Arc<RenderImage>>,
    thumb_failed: bool,
}

/// Renders the Practice Statistics, Folder Progress, Ratings/Notes, and Backup v2 modal.
pub fn render_stats_modal(
    app: &mut RefFlowApp,
    _window: &mut Window,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let today = platform::local_today_date_key();
    let summary = compute_summary(&app.data, app.active_history(), &today);
    let folder_progress = compute_folder_progress(&app.data.library, app.active_history());
    let all_recent = recent_practice_items(&app.data);
    let total_recent_count = all_recent.len();

    let focused_note_id: Option<String> = match &app.text_focus {
        Some(TextInputTarget::StatsNote(id)) => Some(id.clone()),
        _ => None,
    };
    let focused_note_draft = app.text_draft.clone();

    let recent_rows: Vec<RecentRowData> = all_recent
        .into_iter()
        .take(MAX_RECENT_ITEMS)
        .map(|item| {
            let (thumb, thumb_failed) = if let Some(path) = item.path.as_deref() {
                let transient = LibraryItem::from_path(path);
                let thumb_img = app.thumbnail_for(&transient);
                let failed = app.is_thumb_failed(&transient);
                (thumb_img, failed)
            } else {
                (None, false)
            };

            RecentRowData {
                id: item.id,
                name: item.name,
                folder: item.folder,
                in_library: item.in_library,
                times: item.stat.times,
                rating: item.stat.rating,
                note: item.stat.note,
                thumb,
                thumb_failed,
            }
        })
        .collect();

    let action_bar = widgets::card()
        .py(theme::SPACE_3)
        .flex_row()
        .items_center()
        .justify_between()
        .gap(theme::SPACE_3)
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(theme::SPACE_2)
                .child(
                    widgets::button(
                        "stats-export-backup-btn",
                        "导出备份 (JSON v2)",
                        ButtonVariant::Primary,
                        ButtonSize::Sm,
                    )
                    .on_click(cx.listener(|app, _ev, _window, cx| {
                        app.prompt_export_backup(cx);
                    })),
                )
                .child(
                    widgets::button(
                        "stats-import-backup-btn",
                        "导入备份 (兼容 Electron v1.2)",
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                    )
                    .on_click(cx.listener(|app, _ev, _window, cx| {
                        app.prompt_import_backup(cx);
                    })),
                ),
        )
        .child(
            widgets::button(
                "stats-clear-all-btn",
                "清空全部统计",
                ButtonVariant::Danger,
                ButtonSize::Sm,
            )
            .on_click(cx.listener(|app, _ev, _window, cx| {
                app.clear_all_history_and_stats(cx);
            })),
        );

    let kpi_row = div()
        .w_full()
        .flex()
        .flex_row()
        .gap(theme::SPACE_3)
        .child(
            widgets::kpi_card(
                "累计练习张次",
                summary.total_drawn_count.to_string(),
                theme::accent_blue(),
            )
            .flex_1()
            .min_w(px(0.0)),
        )
        .child(
            widgets::kpi_card(
                "累计练习时长",
                format_duration_human(summary.total_seconds),
                theme::accent_purple(),
            )
            .flex_1()
            .min_w(px(0.0)),
        )
        .child(
            widgets::kpi_card(
                "连续打卡天数",
                format!("{} 天", summary.streak_days),
                theme::accent_amber(),
            )
            .flex_1()
            .min_w(px(0.0)),
        )
        .child(
            widgets::kpi_card(
                "当前库完成率",
                format!(
                    "{:.1}% ({}/{})",
                    summary.completion_rate, summary.library_drawn, summary.library_total
                ),
                theme::accent_green(),
            )
            .flex_1()
            .min_w(px(0.0)),
        );

    let mut folder_section = widgets::card().gap(theme::SPACE_3).child(
        div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(widgets::section_label("文件夹完成进度"))
            .child(
                div()
                    .text_xs()
                    .text_color(theme::text_muted())
                    .child(format!("{} 个分组", folder_progress.len())),
            ),
    );

    if folder_progress.is_empty() {
        folder_section = folder_section.child(
            div()
                .text_xs()
                .text_color(theme::text_muted())
                .py(theme::SPACE_2)
                .child("当前素材库为空，导入参考图后将按文件夹统计进度"),
        );
    } else {
        for fp in folder_progress {
            let fill = if fp.percent >= 100.0 {
                theme::accent_green()
            } else {
                theme::accent_blue()
            };
            folder_section = folder_section.child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(theme::SPACE_1)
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
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme::text_primary())
                                    .truncate()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .child(fp.folder),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_secondary())
                                    .flex_shrink_0()
                                    .child(format!(
                                        "{} / {} ({:.1}%)",
                                        fp.drawn, fp.total, fp.percent
                                    )),
                            ),
                    )
                    .child(widgets::progress_bar(fp.percent / 100.0, fill, px(6.0))),
            );
        }
    }

    let recent_header_label = if total_recent_count > MAX_RECENT_ITEMS {
        format!("最近练习记录（显示前 {MAX_RECENT_ITEMS} / 共 {total_recent_count} 条）")
    } else {
        format!("最近练习记录 ({total_recent_count})")
    };

    let mut recent_section = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(theme::SPACE_2)
        .child(widgets::section_label(recent_header_label));

    if recent_rows.is_empty() {
        recent_section = recent_section.child(widgets::empty_state(
            "◷",
            "暂无练习记录",
            "完成任意参考图练习后，这里将展示缩略图、星级评分与备注",
        ));
    } else {
        for (idx, row) in recent_rows.into_iter().enumerate() {
            let is_editing_note = focused_note_id.as_deref() == Some(row.id.as_str());

            let thumb_el = if let Some(image) = row.thumb {
                div()
                    .w(px(40.0))
                    .h(px(40.0))
                    .rounded(theme::RADIUS_MD)
                    .bg(theme::bg_canvas())
                    .border_1()
                    .border_color(theme::border_subtle())
                    .overflow_hidden()
                    .flex_shrink_0()
                    .child(
                        img(image)
                            .w(px(40.0))
                            .h(px(40.0))
                            .object_fit(ObjectFit::Cover),
                    )
            } else {
                div()
                    .w(px(40.0))
                    .h(px(40.0))
                    .rounded(theme::RADIUS_MD)
                    .bg(theme::bg_control())
                    .border_1()
                    .border_color(if row.thumb_failed {
                        theme::border_red()
                    } else {
                        theme::border_subtle()
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(if row.thumb_failed {
                        theme::danger_red()
                    } else {
                        theme::text_muted()
                    })
                    .child(if row.thumb_failed { "!" } else { "图" })
            };

            let mut stars_row = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .flex_shrink_0();

            for star in 1u8..=5 {
                let filled = star <= row.rating;
                let new_rating = if row.rating == star { 0 } else { star };
                let id_for_star = row.id.clone();
                stars_row = stars_row.child(
                    div()
                        .id(SharedString::from(format!("stats-star-{idx}-{star}")))
                        .w(px(22.0))
                        .h(px(22.0))
                        .rounded(theme::RADIUS_SM)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_sm()
                        .text_color(if filled {
                            theme::accent_yellow()
                        } else {
                            theme::text_muted()
                        })
                        .hover(|h| h.bg(theme::bg_control()).text_color(theme::accent_yellow()))
                        .on_click(cx.listener(move |app, _ev, _window, cx| {
                            app.set_item_rating(&id_for_star, new_rating, cx);
                        }))
                        .child(if filled { "★" } else { "☆" }),
                );
            }

            let source_badge = if row.in_library {
                widgets::badge(
                    row.folder,
                    theme::text_secondary(),
                    theme::bg_control(),
                    Some(theme::border_subtle()),
                )
            } else {
                widgets::badge(
                    "已移出库",
                    theme::accent_amber(),
                    theme::accent_amber_soft(),
                    Some(theme::border_amber()),
                )
            };

            let note_row = if is_editing_note {
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(theme::SPACE_2)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .h(px(28.0))
                            .px(theme::SPACE_2)
                            .rounded(theme::RADIUS_MD)
                            .bg(theme::bg_app())
                            .border_1()
                            .border_color(theme::accent_blue())
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(2.0))
                            .overflow_hidden()
                            .child(if focused_note_draft.is_empty() {
                                div()
                                    .text_xs()
                                    .text_color(theme::text_muted())
                                    .truncate()
                                    .child("输入备注（Enter 保存，Esc 取消）...")
                            } else {
                                div()
                                    .text_xs()
                                    .text_color(theme::text_primary())
                                    .truncate()
                                    .child(focused_note_draft.clone())
                            })
                            .child(
                                div()
                                    .w(px(1.5))
                                    .h(px(12.0))
                                    .flex_shrink_0()
                                    .bg(theme::accent_blue()),
                            ),
                    )
                    .child(
                        widgets::button(
                            SharedString::from(format!("stats-note-save-{idx}")),
                            "保存",
                            ButtonVariant::Primary,
                            ButtonSize::Xs,
                        )
                        .on_click(cx.listener(|app, _ev, _window, cx| {
                            app.commit_text_input(cx);
                        })),
                    )
                    .child(
                        widgets::button(
                            SharedString::from(format!("stats-note-cancel-{idx}")),
                            "取消",
                            ButtonVariant::Ghost,
                            ButtonSize::Xs,
                        )
                        .on_click(cx.listener(|app, _ev, _window, cx| {
                            app.text_focus = None;
                            app.text_draft.clear();
                            cx.notify();
                        })),
                    )
            } else {
                let id_for_note = row.id.clone();
                let initial_note = row.note.clone();
                let has_note = !row.note.is_empty();
                div().w_full().flex().flex_row().items_center().child(
                    div()
                        .id(SharedString::from(format!("stats-note-btn-{idx}")))
                        .w_full()
                        .px(theme::SPACE_2)
                        .py(px(3.0))
                        .rounded(theme::RADIUS_SM)
                        .cursor_pointer()
                        .border_1()
                        .border_color(theme::border_subtle())
                        .bg(theme::bg_app())
                        .hover(|h| h.border_color(theme::border_blue()))
                        .on_click(cx.listener(move |app, _ev, window, cx| {
                            let focus_handle = app.focus_handle.clone();
                            window.focus(&focus_handle, cx);
                            app.begin_text_input(
                                TextInputTarget::StatsNote(id_for_note.clone()),
                                initial_note.clone(),
                                cx,
                            );
                        }))
                        .child(
                            div()
                                .text_xs()
                                .text_color(if has_note {
                                    theme::text_secondary()
                                } else {
                                    theme::text_muted()
                                })
                                .truncate()
                                .child(if has_note {
                                    row.note
                                } else {
                                    "添加备注".to_string()
                                }),
                        ),
                )
            };

            let row_el = div()
                .w_full()
                .flex()
                .flex_col()
                .gap(theme::SPACE_2)
                .px(theme::SPACE_3)
                .py(theme::SPACE_3)
                .rounded(theme::RADIUS_LG)
                .bg(theme::bg_elevated())
                .border_1()
                .border_color(if is_editing_note {
                    theme::border_blue()
                } else {
                    theme::border_subtle()
                })
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(theme::SPACE_3)
                        .child(thumb_el)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .min_w(px(0.0))
                                .flex_1()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::MEDIUM)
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
                                        .child(source_badge)
                                        .child(widgets::badge(
                                            format!("×{}", row.times),
                                            theme::accent_blue(),
                                            theme::accent_blue_soft(),
                                            Some(theme::border_blue()),
                                        )),
                                ),
                        )
                        .child(stars_row),
                )
                .child(note_row);

            recent_section = recent_section.child(row_el);
        }
    }

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(theme::SPACE_4)
        .child(action_bar)
        .child(kpi_row)
        .child(folder_section)
        .child(recent_section);

    let close_btn = widgets::button(
        "stats-modal-close",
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
        .justify_end()
        .child(
            widgets::button(
                "stats-footer-close-btn",
                "关闭",
                ButtonVariant::Secondary,
                ButtonSize::Md,
            )
            .on_click(cx.listener(|app, _ev, _window, cx| {
                app.close_modal(cx);
            })),
        );

    widgets::modal_shell(
        "stats-modal",
        px(880.0),
        px(760.0),
        "练习统计与备份",
        Some(SharedString::from(
            "查看练习KPI、分组完成进度、星级备注，并管理 Backup v2 JSON 导入导出",
        )),
        close_btn,
        body,
        Some(footer.into_any_element()),
    )
}
