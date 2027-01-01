//! The model and the effort of a session, and how models are grouped and named in their menu.

use gpui::{AnyElement, FontWeight, MouseButton, SharedString, div, prelude::*, px, relative};
use karas_core::agents::models::{AgentLaunch, compact_tokens};
use karas_core::system::i18n::tr;
use karas_core::transcript::TranscriptSnapshot;
use crate::chat::chat_view::ChatBodyProps;
use crate::ui::components::{floating, menu_row, svg_icon};
use crate::ui::mark::Key;
use crate::ui::motion::{come_and_go, render_overlay_scrollbar};
use crate::ui::theme::with_alpha;

/// The model a session runs, or will once it starts.
pub(crate) fn active_model<'a>(t: &'a TranscriptSnapshot, launch: &'a AgentLaunch) -> &'a str {
    if t.settings.model.is_empty() { &launch.current_model } else { &t.settings.model }
}

pub(crate) fn active_effort<'a>(t: &'a TranscriptSnapshot, launch: &'a AgentLaunch) -> &'a str {
    let efforts = [t.settings.effort.as_str(), launch.current_effort.as_str(), "medium"];
    efforts.into_iter().find(|effort| !effort.is_empty()).unwrap_or_default()
}

/// Whether `m` is the model a session reports, with or without its provider prefix.
pub(crate) fn is_model_selected(
    m: &karas_core::agents::models::AgentModelOption,
    active_model_id: &str,
) -> bool {
    let is_suffix = |long: &str, short: &str| {
        long.strip_suffix(short).is_some_and(|head| head.is_empty() || head.ends_with('/'))
    };
    !active_model_id.is_empty()
        && (is_suffix(active_model_id, &m.id) || is_suffix(&m.id, active_model_id))
}

/// Derives a clean section header from the model's real selector (`id`) and `group`
/// (e.g. `magpie/glm-gateway/gemini-4-neon` -> `"magpie / glm-gateway"`,
/// `magpie/auto/glm-5.3-flash` -> `"magpie / auto"`, `glm-gateway/claude-opus-5-5` -> `"glm-gateway"`).
pub(crate) fn model_picker_group_key(m: &karas_core::agents::models::AgentModelOption) -> String {
    let parts: Vec<&str> = m.id.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() >= 3 {
        format!("{} / {}", parts[0], parts[1])
    } else if parts.len() == 2 {
        parts[0].to_string()
    } else if !m.group.is_empty() {
        m.group.clone()
    } else {
        "Other".to_string()
    }
}

pub(super) fn model_group_sort_rank(group_key: &str) -> u8 {
    if group_key.ends_with("/ auto") || group_key == "auto" {
        2
    } else if group_key.starts_with("magpie / ") {
        1
    } else {
        0
    }
}

/// Strips Magpie's synthetic `" · routing group"` / `" · GLM Gateway"` suffix from the primary
/// model title because the section header and exact monospace selector already show the provider/route.
pub(crate) fn format_model_picker_title(m: &karas_core::agents::models::AgentModelOption) -> (String, bool) {
    let is_auto = m.id.contains("/auto/")
        || m.label.to_ascii_lowercase().contains("routing group");
    let raw = m.display_name().trim();
    let title = if let Some((head, tail)) = raw.split_once(" · ") {
        let tl = tail.trim().to_ascii_lowercase();
        if tl == "routing group" || tl == "glm gateway" || tl == "chatgpt" || tl == "zcode" {
            head.trim().to_string()
        } else {
            raw.to_string()
        }
    } else {
        raw.to_string()
    };
    (title, is_auto)
}

pub(super) fn render_model_menu(p: &ChatBodyProps<'_>) -> Option<impl IntoElement> {
    let (th, lang) = (p.theme, p.lang);
    p.exits.here.models.shown().map(|(active_model_id, gone)| {
        let mq = p.model_search_query.trim().to_lowercase();
        let mut matched: Vec<&karas_core::agents::models::AgentModelOption> = p
            .launch
            .models
            .iter()
            .filter(|m| {
                mq.is_empty()
                    || m.id.to_lowercase().contains(&mq)
                    || m.label.to_lowercase().contains(&mq)
                    || m.group.to_lowercase().contains(&mq)
            })
            .collect();

        // Sort cleanly by derived provider/sub-provider group (putting active model first when
        // unfiltered, and direct providers / specific gateways before `magpie / auto`).
        matched.sort_by(|a, b| {
            let a_sel = is_model_selected(a, active_model_id);
            let b_sel = is_model_selected(b, active_model_id);
            let a_grp = model_picker_group_key(a);
            let b_grp = model_picker_group_key(b);
            let a_rank = model_group_sort_rank(&a_grp);
            let b_rank = model_group_sort_rank(&b_grp);
            (
                !(mq.is_empty() && a_sel),
                a_rank,
                a_grp,
                a.id.as_str(),
            )
                .cmp(&(
                    !(mq.is_empty() && b_sel),
                    b_rank,
                    b_grp,
                    b.id.as_str(),
                ))
        });

        let total_matched = matched.len();
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut last_section = String::new();
        for (idx, m) in matched.into_iter().take(200).enumerate() {
            let selected = is_model_selected(m, active_model_id);
            let section = if mq.is_empty() && selected && idx == 0 {
                tr(lang, "Current", "当前使用").to_string()
            } else {
                model_picker_group_key(m)
            };
            if !section.is_empty() && section != last_section {
                let top_pad = if rows.is_empty() { 2.0 } else { 8.0 };
                last_section = section.clone();
                rows.push(
                    div()
                        .px(px(10.0))
                        .pt(px(top_pad))
                        .pb(px(3.0))
                        .text_size(px(10.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(with_alpha(th.muted_fg, 0.78))
                        .child(if section == "Other" {
                            tr(lang, "Other", "其他").to_string()
                        } else {
                            section
                        })
                        .into_any_element(),
                );
            }

            let (clean_title, is_auto_route) = format_model_picker_title(m);
            let mid = m.id.clone();
            let cb = p.cb.on_select_model.clone();
            let ctx_badge = (m.context_window > 0).then(|| compact_tokens(m.context_window));
            rows.push(
                menu_row(SharedString::from(format!("mdl-opt-{idx}")), selected, th)
                    .py(px(5.0))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        cb(mid.clone());
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.5))
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .min_w_0()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex_shrink(1.0)
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .whitespace_nowrap()
                                            .child(clean_title),
                                    )
                                    .when(is_auto_route, |d| {
                                        d.child(
                                            div()
                                                .flex_shrink_0()
                                                .px(px(4.5))
                                                .py(px(0.5))
                                                .rounded(px(4.0))
                                                .bg(with_alpha(th.primary, 0.14))
                                                .text_size(px(9.5))
                                                .font_family(th.fonts.mono)
                                                .text_color(th.primary)
                                                .child("auto"),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .font_family(th.fonts.mono)
                                    .text_color(with_alpha(th.muted_fg, 0.78))
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(m.id.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .flex_shrink_0()
                            .when_some(ctx_badge, |d, badge| {
                                d.child(
                                    div()
                                        .px(px(5.5))
                                        .py(px(1.5))
                                        .rounded(px(5.0))
                                        .bg(th.muted)
                                        .text_size(px(10.0))
                                        .font_family(th.fonts.mono)
                                        .text_color(th.muted_fg)
                                        .child(badge),
                                )
                            })
                            .when(selected, |d| {
                                d.child(svg_icon("icons/check.svg", 12.0, th.primary))
                            }),
                    )
                    .into_any_element(),
            );
        }
        if rows.is_empty() {
            rows.push(
                div()
                    .px(px(10.0))
                    .py(px(14.0))
                    .text_size(px(12.0))
                    .text_color(th.muted_fg)
                    .child(tr(lang, "No matching models", "无匹配模型"))
                    .into_any_element(),
            );
        }

        // Room for every model under a heading of its own, as far as there is any above the
        // composer. What a search leaves doesn't count, or the search field would move.
        let room = f32::from(p.chat_scroll_handle.bounds().size.height) - 14.0;
        let height = (60.0 + 78.0 * p.launch.models.len() as f32).min(room).clamp(180.0, 360.0);
        come_and_go(
            "cmp-model-pop-anim",
            gone,
            4.0,
            floating(div().key("composer-model-popover"), 12.0, th)
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .absolute()
                .bottom(relative(1.0))
                .mb(px(6.0))
                .left(px(0.0))
                .w(px(380.0))
                .h(px(height))
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(
                    div()
                        .p(px(8.0))
                        .border_b_1()
                        .border_color(th.divider)
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .px(px(8.0))
                                .py(px(5.0))
                                .rounded(px(7.0))
                                .bg(th.muted)
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(svg_icon("icons/search.svg", 12.0, th.muted_fg))
                                .child(div().flex_1().min_w_0().child(p.model_search_input.clone())),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .px(px(5.5))
                                .py(px(2.0))
                                .rounded(px(5.0))
                                .bg(with_alpha(th.fg, if th.dark { 0.06 } else { 0.05 }))
                                .text_size(px(10.0))
                                .font_family(th.fonts.mono)
                                .text_color(th.muted_fg)
                                .child(format!("{total_matched}")),
                        ),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .id("mdl-list-scroll")
                                .track_scroll(&p.model_list_scroll)
                                .on_scroll(|_, _, cx| cx.stop_propagation())
                                .flex_1()
                                .min_h_0()
                                .p(px(6.0))
                                .pr(px(12.0))
                                .overflow_y_scroll()
                                .child(
                                    div()
                                        .w_full()
                                        .flex()
                                        .flex_col()
                                        .gap(px(1.0))
                                        .children(rows),
                                ),
                        )
                        .children(render_overlay_scrollbar(&p.model_list_scroll, th)),
                ),
        )
    })
}

pub(super) fn render_effort_menu(
    p: &ChatBodyProps<'_>,
    available_efforts: Vec<String>,
) -> Option<impl IntoElement> {
    let th = p.theme;
    p.exits.here.efforts.shown().map(|(active_effort, gone)| {
        let levels = if available_efforts.is_empty() {
            vec![
                "low".to_string(),
                "medium".to_string(),
                "high".to_string(),
                "xhigh".to_string(),
            ]
        } else {
            available_efforts
        };
        let mut pills = Vec::new();
        for lvl in levels {
            let selected = lvl == *active_effort;
            let l_clone = lvl.clone();
            let cb = p.cb.on_select_effort.clone();
            pills.push(
                menu_row(SharedString::from(format!("eff-opt-{lvl}")), selected, th)
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        cb(l_clone.clone());
                    })
                    .child(div().flex_1().child(lvl))
                    .when(selected, |d| {
                        d.child(svg_icon("icons/check.svg", 12.0, th.primary))
                    })
                    .into_any_element(),
            );
        }
        come_and_go(
            "cmp-effort-pop-anim",
            gone,
            4.0,
            floating(div().key("composer-effort-popover"), 12.0, th)
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .absolute()
                .bottom(relative(1.0))
                .mb(px(6.0))
                .left(px(156.0))
                .w(px(180.0))
                .p(px(5.0))
                .flex()
                .flex_col()
                .gap(px(1.0))
                .children(pills),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::message::clean_image_placeholder_lines;

    #[test]
    fn model_picker_derives_subprovider_group_and_strips_routing_group_suffix() {
        let m_auto = karas_core::agents::models::AgentModelOption {
            id: "magpie/auto/glm-5.3-flash".into(),
            label: "GLM-5.3-Flash · routing group".into(),
            group: "magpie".into(),
            description: String::new(),
            efforts: vec![],
            has_efforts: false,
            default_effort: String::new(),
            context_window: 1_000_000,
        };
        assert_eq!(model_picker_group_key(&m_auto), "magpie / auto");
        assert_eq!(
            format_model_picker_title(&m_auto),
            ("GLM-5.3-Flash".to_string(), true)
        );

        let m_gw = karas_core::agents::models::AgentModelOption {
            id: "magpie/glm-gateway/gemini-4-neon".into(),
            label: "Gemini 4 Neon · GLM Gateway".into(),
            group: "magpie".into(),
            description: String::new(),
            efforts: vec![],
            has_efforts: false,
            default_effort: String::new(),
            context_window: 1_048_576,
        };
        assert_eq!(model_picker_group_key(&m_gw), "magpie / glm-gateway");
        assert_eq!(
            format_model_picker_title(&m_gw),
            ("Gemini 4 Neon".to_string(), false)
        );

        assert_eq!(
            clean_image_placeholder_lines("[Image #1, 1568x1295] 这个模型选项", true),
            "这个模型选项"
        );
    }
}
