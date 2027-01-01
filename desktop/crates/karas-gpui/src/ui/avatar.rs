//! The pictures of bots and agents.

use gpui::{AnyElement, FontWeight, ImageSource, div, img, prelude::*, px};
use karas_core::bots::workspace::{BOT_COLORS, KarasBot};
use crate::content::image_cache::load_data_url_image;
use crate::ui::components::agent_mark;
use crate::ui::mascot::{corner, render_mascot};
use crate::ui::theme::{KarasTheme, hex_to_hsla, with_alpha};

pub fn render_bot_avatar(bot: &KarasBot, size_px: f32, th: KarasTheme) -> AnyElement {
    if let Some(data_url) = bot.photo()
        && let Some(cached) = load_data_url_image(data_url)
    {
        return div()
            .size(px(size_px))
            .rounded(px(corner(size_px)))
            .overflow_hidden()
            .flex_shrink_0()
            .child(
                img(ImageSource::Render(cached.render))
                    .size(px(size_px))
                    .rounded(px(corner(size_px)))
                    .object_fit(gpui::ObjectFit::Cover),
            )
            .into_any_element();
    }
    let accent = hex_to_hsla(if bot.color.is_empty() { BOT_COLORS[0] } else { &bot.color });
    if let Some(mascot) = render_mascot(&bot.mascot, accent, size_px) {
        return mascot;
    }
    div()
        .size(px(size_px))
        .rounded(px(corner(size_px)))
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .bg(with_alpha(accent, 0.16))
        .text_size(px((size_px * 0.52).max(10.0)))
        .font_weight(FontWeight::MEDIUM)
        .text_color(th.fg)
        .child(bot.glyph())
        .into_any_element()
}

pub fn render_agent_mark(agent: &str, active: bool, size_px: f32, th: KarasTheme) -> AnyElement {
    let color = if active {
        th.fg
    } else {
        with_alpha(th.muted_fg, 0.78)
    };
    agent_mark(agent, size_px, active, color).into_any_element()
}
