use gpui::{
    Context, FontWeight, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window,
    div, px,
};

use crate::app_state::{PendingAction, RefFlowApp};
use crate::ui::theme;
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};

/// Renders the amber confirmation modal when leaving or closing with unsaved preset changes.
pub fn render_unsaved_modal(
    app: &mut RefFlowApp,
    _window: &mut Window,
    cx: &mut Context<RefFlowApp>,
) -> impl IntoElement {
    let preset_name = app
        .active_preset()
        .map_or_else(|| "当前预设".to_string(), |p| p.name.clone());

    let (action_label, action_detail) = match app.pending_action.as_ref() {
        Some(PendingAction::SwitchPreset(target_id)) => {
            let target_suffix = app
                .data
                .presets
                .iter()
                .find(|p| p.id == *target_id)
                .map_or_else(String::new, |p| format!("「{}」", p.name));
            ("切换预设", format!("待执行操作：切换至预设{target_suffix}"))
        }
        Some(PendingAction::ExitPreset) => (
            "退出预设",
            "待执行操作：退出当前预设并返回默认素材库".to_string(),
        ),
        Some(PendingAction::CreatePreset) => (
            "创建预设",
            "待执行操作：基于当前工作区创建新预设".to_string(),
        ),
        Some(PendingAction::ResetDefaults) => (
            "恢复默认",
            "待执行操作：恢复默认训练参数与课程阶段".to_string(),
        ),
        Some(PendingAction::CloseWindow) => {
            ("关闭窗口", "待执行操作：关闭 RefFlow 窗口".to_string())
        }
        None => ("继续操作", "待执行操作：离开当前预设状态".to_string()),
    };

    let header = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(theme::SPACE_3)
        .px(theme::SPACE_5)
        .py(theme::SPACE_4)
        .bg(theme::accent_amber_soft())
        .border_b_1()
        .border_color(theme::border_amber())
        .child(
            div()
                .w(px(36.0))
                .h(px(36.0))
                .rounded(theme::RADIUS_PILL)
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .bg(theme::bg_surface())
                .border_1()
                .border_color(theme::border_amber())
                .text_base()
                .font_weight(FontWeight::BOLD)
                .text_color(theme::accent_amber())
                .child("!"),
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
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::text_primary())
                        .child("预设存在未保存的修改"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::accent_amber())
                        .truncate()
                        .child(preset_name.clone()),
                ),
        )
        .child(widgets::badge(
            action_label,
            theme::accent_amber(),
            theme::bg_surface(),
            Some(theme::border_amber()),
        ));

    let body = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(theme::SPACE_3)
        .px(theme::SPACE_5)
        .py(theme::SPACE_4)
        .child(
            div()
                .text_sm()
                .text_color(theme::text_secondary())
                .child(format!(
                    "预设「{preset_name}」的参数、课程阶段、素材库或独立已画记录已发生变更，尚未写入预设。"
                )),
        )
        .child(
            div()
                .w_full()
                .px(theme::SPACE_3)
                .py(theme::SPACE_2)
                .rounded(theme::RADIUS_MD)
                .bg(theme::bg_app())
                .border_1()
                .border_color(theme::border_amber())
                .text_xs()
                .text_color(theme::accent_amber())
                .child(action_detail),
        );

    let footer = div()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_end()
        .gap(theme::SPACE_2)
        .px(theme::SPACE_5)
        .py(theme::SPACE_3)
        .bg(theme::bg_elevated())
        .border_t_1()
        .border_color(theme::border_subtle())
        .child(
            widgets::button(
                "unsaved-save-continue-btn",
                "保存并继续",
                ButtonVariant::Primary,
                ButtonSize::Md,
            )
            .on_click(cx.listener(|app, _ev, window, cx| {
                app.resolve_unsaved(true, window, cx);
            })),
        )
        .child(
            widgets::button(
                "unsaved-discard-btn",
                "丢弃修改",
                ButtonVariant::Danger,
                ButtonSize::Md,
            )
            .on_click(cx.listener(|app, _ev, window, cx| {
                app.resolve_unsaved(false, window, cx);
            })),
        )
        .child(
            widgets::button(
                "unsaved-cancel-btn",
                "取消",
                ButtonVariant::Ghost,
                ButtonSize::Md,
            )
            .on_click(cx.listener(|app, _ev, _window, cx| {
                app.cancel_unsaved(cx);
            })),
        );

    let content = div()
        .w_full()
        .flex()
        .flex_col()
        .border_1()
        .border_color(theme::border_amber())
        .rounded(theme::RADIUS_XL)
        .overflow_hidden()
        .child(header)
        .child(body)
        .child(footer);

    widgets::modal_overlay("unsaved-modal", px(460.0), content)
}
