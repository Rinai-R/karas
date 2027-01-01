//! Native GPUI renderer for Karas OpenUI component trees (`karas_core::agents::openui::OpenUiNode`).

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui::{
    AnyElement, App, ElementId, FontWeight, Hsla, SharedString, Window, div, prelude::*, px,
    relative,
};
use karas_core::agents::openui::{OpenUiNode, OpenUiValue};
use karas_core::system::i18n::{Lang, tr};

use crate::ui::components::{InputEvent, KarasTextInput, svg_icon};
use crate::ui::mark::Key;
use crate::ui::theme::{KarasTheme, with_alpha};

pub struct OpenUiRenderProps<'a> {
    pub form_key: String,
    pub message_id: String,
    pub block_line: usize,
    pub theme: KarasTheme,
    pub lang: Lang,
    pub values: &'a BTreeMap<String, serde_json::Value>,
    pub submitted: bool,
    pub on_change: Arc<dyn Fn(String, String, serde_json::Value) + 'static>,
    pub on_submit: Arc<
        dyn Fn(String, usize, Option<String>, String, BTreeMap<String, serde_json::Value>)
            + 'static,
    >,
}

pub fn render_openui_block(node: &OpenUiNode, props: &OpenUiRenderProps<'_>) -> AnyElement {
    render_node(node, props, None, "0")
}

/// Holds the cards of the agent's last message above its terminal, which can only show their source.
pub fn render_card_dock(
    cards: Vec<AnyElement>,
    th: KarasTheme,
    lang: Lang,
    on_close: impl Fn() + 'static,
) -> AnyElement {
    div()
        .key("card-dock")
        .w_full()
        .max_h(relative(0.55))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .border_b_1()
        .border_color(th.divider)
        .child(
            div()
                .h(px(30.0))
                .flex_shrink_0()
                .pl(px(16.0))
                .pr(px(10.0))
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(11.5))
                .text_color(th.muted_fg)
                .child(tr(lang, "From the agent's last message", "来自智能体的上一条消息"))
                .child(
                    div()
                        .key("card-dock-close")
                        .size(px(22.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(th.hover))
                        .on_click(move |_, _, _| on_close())
                        .child(svg_icon("icons/x.svg", 12.0, th.muted_fg)),
                ),
        )
        .child(
            div()
                .id("card-dock-scroll")
                .min_h_0()
                .overflow_y_scroll()
                .px(px(16.0))
                .pb(px(12.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .children(cards.into_iter().map(|card| {
                    div().w_full().max_w(px(780.0)).mx_auto().flex_shrink_0().child(card)
                })),
        )
        .into_any_element()
}

fn render_node(
    node: &OpenUiNode,
    props: &OpenUiRenderProps<'_>,
    form_name: Option<&str>,
    path: &str,
) -> AnyElement {
    match node.kind.as_str() {
        "Card" => render_card(node, props, form_name, path),
        "Stack" | "Col" => render_stack(node, props, form_name, path),
        "Row" => render_row(node, props, form_name, path),
        "Grid" => render_grid(node, props, form_name, path),
        "Header" | "Heading" => render_header(node, props),
        "Text" => render_text(node, props),
        "Badge" => render_badge(node, props),
        "Metric" | "KPI" | "Stat" => render_metric(node, props),
        "Divider" => render_divider(props),
        "Table" => render_table(node, props),
        "List" => render_list(node, props, form_name, path),
        "Alert" => render_alert(node, props),
        "Progress" => render_progress(node, props),
        "KeyValue" => render_key_value(node, props),
        "Steps" => render_steps(node, props),
        "Timeline" => render_timeline(node, props),
        "BarChart" | "Chart" => render_bar_chart(node, props),
        "LineChart" => render_line_chart(node, props),
        "Tabs" => render_tabs(node, props, form_name, path),
        "Tab" => render_tab_panel(node, props, form_name, path),
        "Form" => render_form(node, props, path),
        "Input" | "TextInput" | "Textarea" => render_input(node, props, path),
        "Select" | "Radio" | "Choice" => render_choice(node, props, path),
        "Checkbox" => render_checkbox(node, props, path),
        "Button" => render_button(node, props, form_name, path),
        _ => render_fallback(node, props, form_name, path),
    }
}

fn val_as_str(val: Option<&OpenUiValue>) -> Option<String> {
    match val? {
        OpenUiValue::Str(s) => Some(s.clone()),
        OpenUiValue::Num(n) => Some(format_num(*n)),
        OpenUiValue::Bool(b) => Some(if *b { "true" } else { "false" }.to_string()),
        _ => None,
    }
}

fn val_as_f64(val: Option<&OpenUiValue>) -> Option<f64> {
    match val? {
        OpenUiValue::Num(n) => Some(*n),
        OpenUiValue::Str(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

fn val_as_bool(val: Option<&OpenUiValue>) -> Option<bool> {
    match val? {
        OpenUiValue::Bool(b) => Some(*b),
        _ => None,
    }
}

fn format_num(n: f64) -> String {
    if n.fract().abs() < 1e-9 {
        format!("{:.0}", n)
    } else {
        let s = format!("{:.2}", n);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn collect_nodes(args: &[OpenUiValue]) -> Vec<&OpenUiNode> {
    let mut out = Vec::new();
    for arg in args {
        match arg {
            OpenUiValue::Node(n) => out.push(n.as_ref()),
            OpenUiValue::List(items) => {
                for item in items {
                    if let OpenUiValue::Node(n) = item {
                        out.push(n.as_ref());
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn collect_strings(val: Option<&OpenUiValue>) -> Vec<String> {
    match val {
        Some(OpenUiValue::List(items)) => items
            .iter()
            .filter_map(|v| val_as_str(Some(v)))
            .collect(),
        Some(other) => val_as_str(Some(other)).into_iter().collect(),
        None => Vec::new(),
    }
}

fn render_children(
    nodes: &[&OpenUiNode],
    props: &OpenUiRenderProps<'_>,
    form_name: Option<&str>,
    path: &str,
) -> Vec<AnyElement> {
    nodes
        .iter()
        .enumerate()
        .map(|(i, child)| render_node(child, props, form_name, &format!("{path}.{i}")))
        .collect()
}

fn render_card(
    node: &OpenUiNode,
    props: &OpenUiRenderProps<'_>,
    form_name: Option<&str>,
    path: &str,
) -> AnyElement {
    let th = props.theme;
    let (title, children_arg_idx, description) = match node.args.first() {
        Some(OpenUiValue::Str(t)) => (Some(t.clone()), 1usize, val_as_str(node.args.get(2))),
        _ => (None, 0usize, None),
    };

    let child_nodes = if children_arg_idx < node.args.len() {
        collect_nodes(&node.args[children_arg_idx..])
    } else {
        Vec::new()
    };

    let mut card = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .p(px(14.0))
        .rounded(px(12.0))
        .bg(th.card)
        .border_1()
        .border_color(th.border);

    if title.is_some() || description.is_some() {
        let mut header = div().flex().flex_col().gap(px(3.0));
        if let Some(t) = title {
            header = header.child(
                div()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(th.fg)
                    .child(t),
            );
        }
        if let Some(desc) = description
            && !desc.trim().is_empty()
        {
            header = header.child(
                div()
                    .text_size(px(12.5))
                    .text_color(th.muted_fg)
                    .child(desc),
            );
        }
        card = card.child(header);
    }

    card.children(render_children(&child_nodes, props, form_name, path))
        .into_any_element()
}

fn render_stack(
    node: &OpenUiNode,
    props: &OpenUiRenderProps<'_>,
    form_name: Option<&str>,
    path: &str,
) -> AnyElement {
    let children = collect_nodes(&node.args);
    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .children(render_children(&children, props, form_name, path))
        .into_any_element()
}

fn render_row(
    node: &OpenUiNode,
    props: &OpenUiRenderProps<'_>,
    form_name: Option<&str>,
    path: &str,
) -> AnyElement {
    let children = collect_nodes(&node.args);
    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .children(render_children(&children, props, form_name, path))
        .into_any_element()
}

fn render_grid(
    node: &OpenUiNode,
    props: &OpenUiRenderProps<'_>,
    form_name: Option<&str>,
    path: &str,
) -> AnyElement {
    let (cols, children) = match node.args.first() {
        Some(OpenUiValue::Num(n)) => {
            let c = (*n as u16).clamp(1, 4);
            (c, collect_nodes(&node.args[1..]))
        }
        _ => (2u16, collect_nodes(&node.args)),
    };

    div()
        .w_full()
        .min_w_0()
        .grid()
        .grid_cols(cols)
        .gap(px(8.0))
        .children(render_children(&children, props, form_name, path))
        .into_any_element()
}

fn render_header(node: &OpenUiNode, props: &OpenUiRenderProps<'_>) -> AnyElement {
    let th = props.theme;
    let title = val_as_str(node.args.first()).unwrap_or_default();
    let (font_size, subtitle) = match node.args.get(1) {
        Some(OpenUiValue::Num(lvl)) => {
            let sz = match *lvl as u8 {
                1 => 17.0,
                2 => 15.0,
                _ => 13.5,
            };
            (sz, val_as_str(node.args.get(2)))
        }
        Some(OpenUiValue::Str(sub)) => (14.5, Some(sub.clone())),
        _ => (14.5, None),
    };

    let mut box_el = div().w_full().flex().flex_col().gap(px(2.0));
    if !title.is_empty() {
        box_el = box_el.child(
            div()
                .text_size(px(font_size))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(th.fg)
                .child(title),
        );
    }
    if let Some(sub) = subtitle
        && !sub.trim().is_empty()
    {
        box_el = box_el.child(
            div()
                .text_size(px(12.5))
                .text_color(th.muted_fg)
                .child(sub),
        );
    }
    box_el.into_any_element()
}

fn render_text(node: &OpenUiNode, props: &OpenUiRenderProps<'_>) -> AnyElement {
    let th = props.theme;
    let text = val_as_str(node.args.first()).unwrap_or_default();
    let variant = val_as_str(node.args.get(1)).unwrap_or_default();
    let color = match variant.to_ascii_lowercase().as_str() {
        "muted" | "secondary" | "subtle" => th.muted_fg,
        "accent" | "primary" | "info" => th.primary,
        "success" => th.success,
        "warning" => th.warning,
        "danger" | "error" => th.danger,
        _ => th.fg,
    };

    div()
        .w_full()
        .min_w_0()
        .text_size(px(13.0))
        .line_height(relative(1.5))
        .text_color(color)
        .child(text)
        .into_any_element()
}

fn semantic_tone_colors(tone: &str, th: KarasTheme) -> (Hsla, Hsla, Hsla) {
    match tone.to_ascii_lowercase().as_str() {
        "accent" | "primary" | "info" | "blue" => (
            with_alpha(th.primary, 0.16),
            th.primary,
            with_alpha(th.primary, 0.40),
        ),
        "success" | "green" | "ok" => (
            with_alpha(th.success, 0.16),
            th.success,
            with_alpha(th.success, 0.40),
        ),
        "warning" | "warn" | "amber" | "yellow" => (
            with_alpha(th.warning, 0.16),
            th.warning,
            with_alpha(th.warning, 0.40),
        ),
        "danger" | "error" | "destructive" | "red" => (
            with_alpha(th.danger, 0.16),
            th.danger,
            with_alpha(th.danger, 0.40),
        ),
        _ => (
            with_alpha(th.muted, 0.85),
            th.fg_secondary,
            with_alpha(th.border, 0.9),
        ),
    }
}

fn render_badge(node: &OpenUiNode, props: &OpenUiRenderProps<'_>) -> AnyElement {
    let text = val_as_str(node.args.first()).unwrap_or_default();
    let tone = val_as_str(node.args.get(1)).unwrap_or_else(|| "default".to_string());
    let (bg, fg, border) = semantic_tone_colors(&tone, props.theme);

    div()
        .flex()
        .flex_row()
        .items_center()
        .self_start()
        .px(px(8.0))
        .py(px(2.5))
        .rounded_full()
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .child(text)
        .into_any_element()
}

fn render_metric(node: &OpenUiNode, props: &OpenUiRenderProps<'_>) -> AnyElement {
    let th = props.theme;
    let label = val_as_str(node.args.first()).unwrap_or_default();
    let value = val_as_str(node.args.get(1)).unwrap_or_default();
    let delta = val_as_str(node.args.get(2)).filter(|s| !s.is_empty() && s != "true" && s != "false");

    let mut value_row = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_baseline()
        .gap_x(px(8.0))
        .child(
            div()
                .text_size(px(20.0))
                .font_weight(FontWeight::BOLD)
                .text_color(th.fg)
                .child(value),
        );

    if let Some(d) = delta {
        let delta_color = if d.starts_with('+') {
            th.success
        } else if d.starts_with('-') {
            th.danger
        } else {
            th.muted_fg
        };
        value_row = value_row.child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(delta_color)
                .child(d),
        );
    }

    div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .p(px(10.0))
        .rounded(px(8.0))
        .bg(with_alpha(th.bg, 0.55))
        .border_1()
        .border_color(with_alpha(th.border, 0.85))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(th.muted_fg)
                .child(label),
        )
        .child(value_row)
        .into_any_element()
}

fn render_divider(props: &OpenUiRenderProps<'_>) -> AnyElement {
    div()
        .w_full()
        .h(px(1.0))
        .bg(props.theme.divider)
        .my(px(2.0))
        .into_any_element()
}

fn render_table(node: &OpenUiNode, props: &OpenUiRenderProps<'_>) -> AnyElement {
    let th = props.theme;
    let columns = collect_strings(node.args.first());
    let rows: Vec<Vec<String>> = match node.args.get(1) {
        Some(OpenUiValue::List(row_vals)) => row_vals
            .iter()
            .map(|row| collect_strings(Some(row)))
            .collect(),
        _ => Vec::new(),
    };

    let col_count = columns
        .len()
        .max(rows.iter().map(Vec::len).max().unwrap_or(0));
    if col_count == 0 {
        return div().into_any_element();
    }

    let mut table = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .rounded(px(8.0))
        .border_1()
        .border_color(th.border)
        .overflow_hidden();

    if !columns.is_empty() {
        let mut head_row = div()
            .w_full()
            .flex()
            .flex_row()
            .bg(with_alpha(th.muted, 0.72));

        for (i, col) in columns.iter().enumerate() {
            let mut cell = div()
                .flex_1()
                .min_w_0()
                .px(px(10.0))
                .py(px(7.0))
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(th.fg)
                .child(col.clone());
            if i + 1 < col_count {
                cell = cell.border_r_1().border_color(th.divider);
            }
            head_row = head_row.child(cell);
        }
        table = table.child(head_row);
    }

    for (r_idx, row) in rows.iter().enumerate() {
        let row_bg = if r_idx % 2 == 1 {
            with_alpha(th.muted, 0.24)
        } else {
            with_alpha(th.bg, 0.35)
        };
        let mut row_el = div()
            .w_full()
            .flex()
            .flex_row()
            .bg(row_bg)
            .border_t_1()
            .border_color(th.divider);

        for c_idx in 0..col_count {
            let text = row.get(c_idx).cloned().unwrap_or_default();
            let mut cell = div()
                .flex_1()
                .min_w_0()
                .px(px(10.0))
                .py(px(6.5))
                .text_size(px(12.5))
                .text_color(th.fg_secondary)
                .child(text);
            if c_idx + 1 < col_count {
                cell = cell.border_r_1().border_color(th.divider);
            }
            row_el = row_el.child(cell);
        }
        table = table.child(row_el);
    }

    table.into_any_element()
}

fn render_list(
    node: &OpenUiNode,
    props: &OpenUiRenderProps<'_>,
    form_name: Option<&str>,
    path: &str,
) -> AnyElement {
    let th = props.theme;
    let items: Vec<&OpenUiValue> = match node.args.first() {
        Some(OpenUiValue::List(list)) => list.iter().collect(),
        _ => node.args.iter().collect(),
    };

    let mut list_el = div().w_full().min_w_0().flex().flex_col().gap(px(5.0));
    for (idx, item) in items.into_iter().enumerate() {
        let row = match item {
            OpenUiValue::Node(child) => render_node(child, props, form_name, &format!("{path}.{idx}")),
            other => {
                let text = val_as_str(Some(other)).unwrap_or_default();
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(th.primary)
                            .child("•"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.0))
                            .line_height(relative(1.45))
                            .text_color(th.fg)
                            .child(text),
                    )
                    .into_any_element()
            }
        };
        list_el = list_el.child(row);
    }
    list_el.into_any_element()
}

fn render_alert(node: &OpenUiNode, props: &OpenUiRenderProps<'_>) -> AnyElement {
    let th = props.theme;
    let (title, body, tone) = match node.args.len() {
        0 => (String::new(), None, "info".to_string()),
        1 => (
            val_as_str(node.args.first()).unwrap_or_default(),
            None,
            "info".to_string(),
        ),
        2 => {
            let a0 = val_as_str(node.args.first()).unwrap_or_default();
            let a1 = val_as_str(node.args.get(1)).unwrap_or_default();
            if matches!(
                a1.to_ascii_lowercase().as_str(),
                "info" | "warn" | "warning" | "error" | "danger" | "success"
            ) {
                (a0, None, a1)
            } else {
                (a0, Some(a1), "info".to_string())
            }
        }
        _ => (
            val_as_str(node.args.first()).unwrap_or_default(),
            val_as_str(node.args.get(1)),
            val_as_str(node.args.get(2)).unwrap_or_else(|| "info".to_string()),
        ),
    };

    let (bg, fg, _) = semantic_tone_colors(&tone, th);
    let mut alert = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(3.0))
        .px(px(12.0))
        .py(px(9.0))
        .rounded(px(8.0))
        .bg(bg)
        .border_l(px(3.0))
        .border_color(fg);

    if !title.is_empty() {
        alert = alert.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(svg_icon("icons/shield-alert.svg", 13.0, fg))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .child(title),
                ),
        );
    }

    if let Some(b) = body
        && !b.is_empty()
    {
        alert = alert.child(
            div()
                .text_size(px(12.5))
                .line_height(relative(1.45))
                .text_color(th.fg_secondary)
                .child(b),
        );
    }

    alert.into_any_element()
}

fn render_progress(node: &OpenUiNode, props: &OpenUiRenderProps<'_>) -> AnyElement {
    let th = props.theme;
    let (label, value, max) = match node.args.first() {
        Some(OpenUiValue::Str(lbl)) => (
            Some(lbl.clone()),
            val_as_f64(node.args.get(1)).unwrap_or(0.0),
            val_as_f64(node.args.get(2)).unwrap_or(100.0),
        ),
        _ => (
            None,
            val_as_f64(node.args.first()).unwrap_or(0.0),
            val_as_f64(node.args.get(1)).unwrap_or(100.0),
        ),
    };

    let ratio = if max > 0.0 {
        (value / max).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let pct_text = format!("{:.0}%", ratio * 100.0);

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(th.fg_secondary)
                        .child(label.unwrap_or_else(|| tr(props.lang, "Progress", "进度").to_string())),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.muted_fg)
                        .child(pct_text),
                ),
        )
        .child(
            div()
                .w_full()
                .h(px(6.0))
                .rounded_full()
                .bg(th.muted)
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(relative(ratio))
                        .rounded_full()
                        .bg(th.primary),
                ),
        )
        .into_any_element()
}

fn render_key_value(node: &OpenUiNode, props: &OpenUiRenderProps<'_>) -> AnyElement {
    let th = props.theme;
    let pairs: Vec<(String, String)> = match node.args.first() {
        Some(OpenUiValue::List(items)) => items
            .iter()
            .filter_map(|item| match item {
                OpenUiValue::List(pair) => {
                    let k = val_as_str(pair.first())?;
                    let v = val_as_str(pair.get(1)).unwrap_or_default();
                    Some((k, v))
                }
                _ => None,
            })
            .collect(),
        _ => {
            let k = val_as_str(node.args.first()).unwrap_or_default();
            let v = val_as_str(node.args.get(1)).unwrap_or_default();
            if k.is_empty() && v.is_empty() {
                Vec::new()
            } else {
                vec![(k, v)]
            }
        }
    };

    let mut container = div().w_full().flex().flex_col().gap(px(6.0));
    for (k, v) in pairs {
        container = container.child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_baseline()
                .justify_between()
                .gap(px(12.0))
                .child(div().text_size(px(12.5)).text_color(th.muted_fg).child(k))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.fg)
                        .child(v),
                ),
        );
    }
    container.into_any_element()
}

fn render_steps(node: &OpenUiNode, props: &OpenUiRenderProps<'_>) -> AnyElement {
    let th = props.theme;
    let items = collect_strings(node.args.first());
    let current = val_as_f64(node.args.get(1)).unwrap_or(1.0).max(1.0) as usize;

    let mut row = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(10.0));

    for (idx, item) in items.into_iter().enumerate() {
        let step_num = idx + 1;
        let (dot_bg, dot_fg, label_fg, weight) = if step_num < current {
            (
                with_alpha(th.success, 0.20),
                th.success,
                th.fg_secondary,
                FontWeight::NORMAL,
            )
        } else if step_num == current {
            (th.primary, th.primary_fg, th.fg, FontWeight::SEMIBOLD)
        } else {
            (th.muted, th.muted_fg, th.muted_fg, FontWeight::NORMAL)
        };

        let dot_content: AnyElement = if step_num < current {
            svg_icon("icons/check.svg", 11.0, dot_fg).into_any_element()
        } else {
            div()
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(dot_fg)
                .child(step_num.to_string())
                .into_any_element()
        };

        row = row.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .size(px(20.0))
                        .rounded_full()
                        .bg(dot_bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .child(dot_content),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(weight)
                        .text_color(label_fg)
                        .child(item),
                ),
        );
    }

    row.into_any_element()
}

fn render_timeline(node: &OpenUiNode, props: &OpenUiRenderProps<'_>) -> AnyElement {
    let th = props.theme;
    let entries: Vec<(String, String)> = match node.args.first() {
        Some(OpenUiValue::List(items)) => items
            .iter()
            .filter_map(|item| match item {
                OpenUiValue::List(pair) => {
                    let t = val_as_str(pair.first())?;
                    let desc = val_as_str(pair.get(1)).unwrap_or_default();
                    Some((t, desc))
                }
                other => Some((String::new(), val_as_str(Some(other))?)),
            })
            .collect(),
        _ => Vec::new(),
    };

    let mut list = div().w_full().flex().flex_col().gap(px(7.0));
    for (time, desc) in entries {
        list = list.child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(10.0))
                .child(
                    div()
                        .w(px(64.0))
                        .flex_shrink_0()
                        .text_size(px(12.0))
                        .text_color(th.muted_fg)
                        .child(time),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .pl(px(10.0))
                        .border_l(px(2.0))
                        .border_color(th.border)
                        .text_size(px(12.5))
                        .text_color(th.fg)
                        .child(desc),
                ),
        );
    }
    list.into_any_element()
}

fn render_bar_chart(node: &OpenUiNode, props: &OpenUiRenderProps<'_>) -> AnyElement {
    let th = props.theme;
    let title = val_as_str(node.args.first()).unwrap_or_default();
    let labels = collect_strings(node.args.get(1));
    let values: Vec<f64> = match node.args.get(2) {
        Some(OpenUiValue::List(vs)) => vs
            .iter()
            .map(|v| val_as_f64(Some(v)).unwrap_or(0.0))
            .collect(),
        _ => Vec::new(),
    };

    let max_val = values
        .iter()
        .copied()
        .fold(0.0_f64, |acc, v| acc.max(v.abs()))
        .max(1e-9);

    let mut chart = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(7.0))
        .p(px(10.0))
        .rounded(px(8.0))
        .bg(with_alpha(th.bg, 0.50))
        .border_1()
        .border_color(with_alpha(th.border, 0.8));

    if !title.is_empty() {
        chart = chart.child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(th.fg_secondary)
                .child(title),
        );
    }

    for (idx, lbl) in labels.into_iter().enumerate() {
        let v = values.get(idx).copied().unwrap_or(0.0);
        let frac = (v.abs() / max_val).clamp(0.02, 1.0) as f32;
        chart = chart.child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(90.0))
                        .flex_shrink_0()
                        .truncate()
                        .text_size(px(12.0))
                        .text_color(th.muted_fg)
                        .child(lbl),
                )
                .child(
                    div()
                        .flex_1()
                        .h(px(10.0))
                        .rounded(px(4.0))
                        .bg(with_alpha(th.muted, 0.7))
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(relative(frac))
                                .rounded(px(4.0))
                                .bg(th.primary),
                        ),
                )
                .child(
                    div()
                        .w(px(44.0))
                        .flex_shrink_0()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(th.fg)
                        .child(format_num(v)),
                ),
        );
    }

    chart.into_any_element()
}

fn render_line_chart(node: &OpenUiNode, props: &OpenUiRenderProps<'_>) -> AnyElement {
    let th = props.theme;
    let title = val_as_str(node.args.first()).unwrap_or_default();
    let labels = collect_strings(node.args.get(1));
    let values: Vec<f64> = match node.args.get(2) {
        Some(OpenUiValue::List(vs)) => vs
            .iter()
            .map(|v| val_as_f64(Some(v)).unwrap_or(0.0))
            .collect(),
        _ => Vec::new(),
    };

    let count = labels.len().min(values.len());
    if count == 0 {
        return div().into_any_element();
    }

    let min_v = values[..count].iter().copied().fold(f64::INFINITY, f64::min);
    let max_v = values[..count]
        .iter()
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let span = (max_v - min_v).max(1e-9);

    let mut chart = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .p(px(10.0))
        .rounded(px(8.0))
        .bg(with_alpha(th.bg, 0.50))
        .border_1()
        .border_color(with_alpha(th.border, 0.8));

    if !title.is_empty() {
        chart = chart.child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(th.fg_secondary)
                .child(title),
        );
    }

    let mut cols = div()
        .w_full()
        .h(px(88.0))
        .flex()
        .flex_row()
        .items_end()
        .gap(px(6.0));

    for i in 0..count {
        let v = values[i];
        let norm = if (max_v - min_v).abs() < 1e-9 {
            0.7_f32
        } else {
            (((v - min_v) / span) as f32).mul_add(0.8, 0.2)
        };
        let bar_h = (52.0 * norm).max(6.0);
        cols = cols.child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_end()
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(th.fg_secondary)
                        .child(format_num(v)),
                )
                .child(
                    div()
                        .w_full()
                        .max_w(px(28.0))
                        .h(px(bar_h))
                        .rounded(px(4.0))
                        .bg(with_alpha(th.primary, 0.82)),
                )
                .child(
                    div()
                        .w_full()
                        .truncate()
                        .text_size(px(10.5))
                        .text_color(th.muted_fg)
                        .child(labels[i].clone()),
                ),
        );
    }

    chart.child(cols).into_any_element()
}

fn render_tabs(
    node: &OpenUiNode,
    props: &OpenUiRenderProps<'_>,
    form_name: Option<&str>,
    path: &str,
) -> AnyElement {
    let th = props.theme;
    let tabs = collect_nodes(&node.args);
    if tabs.is_empty() {
        return div().into_any_element();
    }

    let tab_state_key = format!("__tab:{path}");
    let active_idx = props
        .values
        .get(&tab_state_key)
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .filter(|&i| i < tabs.len())
        .unwrap_or(0);

    let mut tab_bar = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(4.0))
        .p(px(3.0))
        .rounded(px(8.0))
        .bg(with_alpha(th.muted, 0.55));

    for (idx, tab_node) in tabs.iter().enumerate() {
        let label = val_as_str(tab_node.args.first())
            .unwrap_or_else(|| format!("{} {}", tr(props.lang, "Tab", "标签"), idx + 1));
        let is_active = idx == active_idx;
        let fk = props.form_key.clone();
        let key = tab_state_key.clone();
        let on_change = props.on_change.clone();

        let btn = div()
            .key(SharedString::from(format!(
                "oui-tab-{}-{}-{}",
                props.form_key, path, idx
            )))
            .px(px(10.0))
            .py(px(4.5))
            .rounded(px(6.0))
            .text_size(px(12.0))
            .font_weight(if is_active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .bg(if is_active {
                th.card
            } else {
                with_alpha(th.card, 0.0)
            })
            .text_color(if is_active { th.fg } else { th.muted_fg })
            .cursor_pointer()
            .on_click(move |_ev, _win, _cx| {
                on_change(fk.clone(), key.clone(), serde_json::json!(idx));
            })
            .child(label);

        tab_bar = tab_bar.child(btn);
    }

    let active_panel = render_tab_panel(
        tabs[active_idx],
        props,
        form_name,
        &format!("{path}.{active_idx}"),
    );

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(tab_bar)
        .child(active_panel)
        .into_any_element()
}

fn render_tab_panel(
    node: &OpenUiNode,
    props: &OpenUiRenderProps<'_>,
    form_name: Option<&str>,
    path: &str,
) -> AnyElement {
    let children = if node.args.len() > 1 {
        collect_nodes(&node.args[1..])
    } else {
        collect_nodes(&node.args)
    };
    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .children(render_children(&children, props, form_name, path))
        .into_any_element()
}

fn render_form(node: &OpenUiNode, props: &OpenUiRenderProps<'_>, path: &str) -> AnyElement {
    let form_name = val_as_str(node.args.first()).filter(|s| !s.is_empty());
    let children = collect_nodes(&node.args[1.min(node.args.len())..]);
    let submit_label = val_as_str(node.args.get(2)).filter(|s| !s.trim().is_empty());

    let mut form_el = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .children(render_children(
            &children,
            props,
            form_name.as_deref(),
            path,
        ));

    if let Some(label) = submit_label {
        let submit_node = OpenUiNode {
            kind: "Button".to_string(),
            args: vec![OpenUiValue::Str(label)],
        };
        form_el = form_el.child(render_button(
            &submit_node,
            props,
            form_name.as_deref(),
            &format!("{path}.submit"),
        ));
    }

    form_el.into_any_element()
}

/// A text field of a form. It keeps its own text while shown and reports every change.
#[derive(IntoElement)]
struct FormInput {
    id: ElementId,
    value: String,
    placeholder: SharedString,
    multiline: bool,
    theme: KarasTheme,
    on_text: Box<dyn Fn(String) + 'static>,
}

impl RenderOnce for FormInput {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (value, multiline, on_text) = (self.value, self.multiline, self.on_text);
        let input = window.use_keyed_state(self.id, cx, |_, cx| {
            let mut input = KarasTextInput::new(cx, "", multiline, !multiline);
            input.font_size = 12.5;
            input.set_text(value, cx);
            cx.subscribe_self(move |_, event: &InputEvent, _| {
                if let InputEvent::Changed(text) = event {
                    on_text(text.clone());
                }
            })
            .detach();
            input
        });
        input.update(cx, |input, _| {
            input.apply_theme(&self.theme);
            input.placeholder = self.placeholder;
        });
        input
    }
}

fn render_input(node: &OpenUiNode, props: &OpenUiRenderProps<'_>, path: &str) -> AnyElement {
    let th = props.theme;
    let is_textarea = node.kind == "Textarea";
    let field_name = val_as_str(node.args.first()).unwrap_or_else(|| format!("field_{path}"));
    let label = val_as_str(node.args.get(1)).unwrap_or_else(|| field_name.clone());
    let required = val_as_bool(node.args.get(2)).unwrap_or(false);
    let placeholder = match node.args.get(2) {
        Some(OpenUiValue::Str(s)) => Some(s.clone()),
        _ => val_as_str(node.args.get(3)),
    }
    .unwrap_or_default();
    let value = props
        .values
        .get(&field_name)
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();

    let field = div()
        .key(SharedString::from(format!("oui-field-{field_name}")))
        .w_full()
        .max_w(px(if is_textarea { 560.0 } else { 380.0 }))
        .min_h(px(if is_textarea { 52.0 } else { 32.0 }))
        .px(px(10.0))
        .py(px(7.0))
        .rounded(px(8.0))
        .bg(with_alpha(th.bg, 0.72))
        .border_1()
        .border_color(th.border)
        .text_size(px(12.5));
    let field = if props.submitted {
        field.text_color(th.fg_secondary).child(value)
    } else {
        let (form_key, name) = (props.form_key.clone(), field_name.clone());
        let on_change = props.on_change.clone();
        field.child(FormInput {
            id: SharedString::from(format!("oui-inp-{}-{path}", props.form_key)).into(),
            value,
            placeholder: placeholder.into(),
            multiline: is_textarea,
            theme: th,
            on_text: Box::new(move |text| {
                on_change(form_key.clone(), name.clone(), serde_json::json!(text));
            }),
        })
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.fg_secondary)
                .child(if required { format!("{label} *") } else { label }),
        )
        .child(field)
        .into_any_element()
}

fn render_choice(node: &OpenUiNode, props: &OpenUiRenderProps<'_>, path: &str) -> AnyElement {
    let th = props.theme;
    let field_name = val_as_str(node.args.first()).unwrap_or_else(|| format!("choice_{path}"));
    let label = val_as_str(node.args.get(1)).unwrap_or_else(|| field_name.clone());
    let options = collect_strings(node.args.get(2));
    let required = val_as_bool(node.args.get(3)).unwrap_or(false);

    let selected = props
        .values
        .get(&field_name)
        .and_then(|v| v.as_str())
        .map(ToOwned::to_owned);

    let label_text = if required {
        format!("{label} *")
    } else {
        label
    };

    let mut pills = div()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(6.0));

    for (idx, opt) in options.into_iter().enumerate() {
        let is_selected = selected.as_deref() == Some(opt.as_str());
        let accent = if props.submitted { th.muted_fg } else { th.primary };
        let fk = props.form_key.clone();
        let fname = field_name.clone();
        let opt_val = opt.clone();
        let on_change = props.on_change.clone();

        let mut pill = div()
            .key(SharedString::from(format!(
                "oui-opt-{}-{}-{}",
                props.form_key, path, idx
            )))
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(7.0))
            .border_1()
            .text_size(px(12.5))
            .font_weight(if is_selected {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .bg(if is_selected {
                with_alpha(accent, 0.18)
            } else {
                with_alpha(th.muted, 0.55)
            })
            .border_color(if is_selected { with_alpha(accent, 0.7) } else { th.border })
            .text_color(match (is_selected, props.submitted) {
                (true, false) => th.primary,
                (false, true) => th.muted_fg,
                _ => th.fg,
            })
            .child(opt);

        if !props.submitted {
            pill = pill
                .cursor_pointer()
                .hover(move |s| {
                    if is_selected {
                        s
                    } else {
                        s.bg(th.hover).border_color(with_alpha(th.primary, 0.55))
                    }
                })
                .on_click(move |_ev, _win, _cx| {
                    on_change(fk.clone(), fname.clone(), serde_json::json!(opt_val));
                });
        }

        pills = pills.child(pill);
    }

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(th.fg_secondary)
                .child(label_text),
        )
        .child(pills)
        .into_any_element()
}

fn render_checkbox(node: &OpenUiNode, props: &OpenUiRenderProps<'_>, path: &str) -> AnyElement {
    let th = props.theme;
    let field_name = val_as_str(node.args.first()).unwrap_or_else(|| format!("check_{path}"));
    let label = val_as_str(node.args.get(1)).unwrap_or_else(|| field_name.clone());
    let required = val_as_bool(node.args.get(2)).unwrap_or(false);

    let checked = props
        .values
        .get(&field_name)
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let fk = props.form_key.clone();
    let fname = field_name.clone();
    let on_change = props.on_change.clone();

    let box_indicator = div()
        .size(px(16.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(if checked { th.primary } else { th.border })
        .bg(if checked {
            th.primary
        } else {
            with_alpha(th.bg, 0.7)
        })
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .children(if checked {
            Some(svg_icon("icons/check.svg", 11.0, th.primary_fg))
        } else {
            None
        });

    let mut row = div()
        .key(SharedString::from(format!(
            "oui-chk-{}-{}",
            props.form_key, path
        )))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .py(px(3.0))
        .child(box_indicator)
        .child(
            div()
                .text_size(px(13.0))
                .text_color(th.fg)
                .child(if required {
                    format!("{label} *")
                } else {
                    label
                }),
        );

    if !props.submitted {
        row = row.cursor_pointer().on_click(move |_ev, _win, _cx| {
            on_change(fk.clone(), fname.clone(), serde_json::json!(!checked));
        });
    } else {
        row = row.opacity(0.65);
    }

    row.into_any_element()
}

fn render_button(
    node: &OpenUiNode,
    props: &OpenUiRenderProps<'_>,
    form_name: Option<&str>,
    path: &str,
) -> AnyElement {
    let th = props.theme;
    let label = val_as_str(node.args.first())
        .unwrap_or_else(|| tr(props.lang, "Submit", "提交").to_string());
    let variant = val_as_str(node.args.get(1)).unwrap_or_else(|| "primary".to_string());

    if props.submitted {
        return div()
            .self_start()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(5.0))
            .py(px(4.0))
            .text_size(px(12.0))
            .text_color(th.muted_fg)
            .child(svg_icon("icons/check.svg", 12.0, th.success))
            .child(tr(props.lang, "Submitted", "已提交"))
            .into_any_element();
    }

    let is_secondary = matches!(
        variant.to_ascii_lowercase().as_str(),
        "secondary" | "outline" | "ghost"
    );

    let msg_id = props.message_id.clone();
    let block_line = props.block_line;
    let form_opt = form_name.map(ToOwned::to_owned);
    let label_for_submit = label.clone();
    let values_snapshot: BTreeMap<String, serde_json::Value> = props
        .values
        .iter()
        .filter(|(k, _)| !k.starts_with("__tab:"))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let on_submit = props.on_submit.clone();

    let (bg, fg, border_col, hover_bg) = if is_secondary {
        (th.muted, th.fg, th.border, th.hover)
    } else {
        (
            th.primary,
            th.primary_fg,
            th.primary,
            with_alpha(th.primary, 0.88),
        )
    };

    div()
        .key(SharedString::from(format!(
            "oui-btn-{}-{}",
            props.form_key, path
        )))
        .self_start()
        .px(px(13.0))
        .py(px(6.5))
        .rounded(px(8.0))
        .bg(bg)
        .border_1()
        .border_color(border_col)
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
        .on_click(move |_ev, _win, _cx| {
            on_submit(
                msg_id.clone(),
                block_line,
                form_opt.clone(),
                label_for_submit.clone(),
                values_snapshot.clone(),
            );
        })
        .child(label)
        .into_any_element()
}

fn render_fallback(
    node: &OpenUiNode,
    props: &OpenUiRenderProps<'_>,
    form_name: Option<&str>,
    path: &str,
) -> AnyElement {
    let th = props.theme;
    let children = collect_nodes(&node.args);
    let texts: Vec<String> = node
        .args
        .iter()
        .filter_map(|v| match v {
            OpenUiValue::Str(s) => Some(s.clone()),
            OpenUiValue::Num(n) => Some(format_num(*n)),
            _ => None,
        })
        .collect();

    let mut el = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .p(px(8.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(th.divider);

    if !texts.is_empty() {
        el = el.child(
            div()
                .text_size(px(12.5))
                .text_color(th.fg_secondary)
                .child(texts.join(" · ")),
        );
    }

    el.children(render_children(&children, props, form_name, path))
        .into_any_element()
}
