//! What stands before the name of a trigger: a picture of Karas, an emoji, or a picture of one's own.

use std::sync::Arc;

use gpui::{AnyElement, Hsla, ImageSource, ObjectFit, div, img, prelude::*, px};
use karas_core::system::config::karas_config_dir;
use karas_core::system::i18n::{Lang, tr};

use crate::chat::steps::ask_in_view;
use crate::content::image_cache::{Thumb, forget_thumb, thumb};
use crate::ui::components::svg_icon;
use crate::ui::theme::hex_to_hsla;

pub const SIDE: f32 = 28.0;
/// How high the small copy of a picture is made, so that a narrow one fills the square as well.
const COPY: f32 = SIDE * 2.5;

/// A color on a dark ground, and the deeper one a light ground needs.
type Tone = (&'static str, &'static str);
const BLUE: Tone = ("#89b4fa", "#1e66f5");
const GREEN: Tone = ("#a6e3a1", "#40a02b");
const PEACH: Tone = ("#fab387", "#e8590c");
const RED: Tone = ("#f38ba8", "#d20f39");
const MAUVE: Tone = ("#cba6f7", "#8839ef");
const YELLOW: Tone = ("#f9e2af", "#c77d0a");
const TEAL: Tone = ("#94e2d5", "#179299");
const PINK: Tone = ("#f5c2e7", "#d14fae");

/// Those that come with Karas, each drawn in one color or in several above each other. What is cut
/// out of them shows the ground.
const OWN: [(&str, &[(&str, Tone)]); 16] = [
    ("bell", &[("icons/trigger/bell.svg", YELLOW)]),
    ("clock", &[("icons/trigger/clock.svg", BLUE)]),
    ("calendar", &[("icons/trigger/calendar.svg", RED)]),
    ("rocket", &[("icons/trigger/rocket.svg", PEACH)]),
    ("code", &[("icons/trigger/code.svg", MAUVE)]),
    ("merge", &[("icons/trigger/merge.svg", GREEN)]),
    ("bug", &[("icons/trigger/bug.svg", RED)]),
    ("mail", &[("icons/trigger/mail.svg", TEAL)]),
    ("chat", &[("icons/trigger/chat.svg", BLUE)]),
    ("news", &[("icons/trigger/news.svg", PINK)]),
    ("chart", &[("icons/trigger/chart.svg", GREEN)]),
    ("server", &[("icons/trigger/server.svg", MAUVE)]),
    ("package", &[("icons/trigger/package.svg", PEACH)]),
    ("shield", &[("icons/trigger/shield.svg", TEAL)]),
    ("star", &[("icons/trigger/star.svg", YELLOW)]),
    ("weather", &[("icons/trigger/weather-sun.svg", YELLOW), ("icons/trigger/weather.svg", BLUE)]),
];

enum Icon<'a> {
    Own(&'static [(&'static str, Tone)]),
    Emoji(&'a str),
    Picture(&'a str),
    Unknown,
}

fn read(icon: &str) -> Icon<'_> {
    let icon = icon.trim();
    if let Some((_, layers)) = OWN.iter().find(|(name, _)| *name == icon) {
        return Icon::Own(layers);
    }
    match icon {
        _ if is_emoji(icon) => Icon::Emoji(icon),
        // A file has a folder before it or a kind at its end.
        _ if icon.contains(['/', '.']) => Icon::Picture(icon),
        _ => Icon::Unknown,
    }
}

/// Whether it is one emoji, which may be made of several signs.
fn is_emoji(text: &str) -> bool {
    let is_key = text.ends_with('\u{20e3}');
    let (mut whole, mut halves, mut is_joined) = (0, 0, false);
    for sign in text.chars() {
        match sign {
            '\u{200d}' => {
                is_joined = true;
                continue;
            }
            // How the one before looks.
            '\u{fe0f}' | '\u{20e3}' | '\u{1f3fb}'..='\u{1f3ff}' | '\u{e0020}'..='\u{e007f}' => {}
            // Two letters are a flag.
            '\u{1f1e6}'..='\u{1f1ff}' => halves += 1,
            '0'..='9' | '#' | '*' if is_key => whole += 1,
            '©' | '®' | '‼' | '⁉' | '™' | 'ℹ' | '〰' | '〽' | '㊗' | '㊙'
            | '\u{2190}'..='\u{2bff}' | '\u{1f000}'..='\u{1faff}' => whole += i32::from(!is_joined),
            _ => return false,
        }
        is_joined = false;
    }
    whole * 2 + halves == 2
}

fn thumb_of(picture: &str) -> Option<Thumb> {
    thumb(picture, &karas_config_dir().to_string_lossy(), COPY)
}

/// Takes no room, and has the picture read while it is in view.
fn ask_for(picture: &str) -> AnyElement {
    let folder = karas_config_dir().to_string_lossy().into_owned();
    ask_in_view(Arc::from(picture), folder, COPY)
}

/// Has pictures read again, as they may be others by now.
pub fn forget<'a>(icons: impl Iterator<Item = &'a str>) {
    for icon in icons {
        if let Icon::Picture(picture) = read(icon) {
            forget_thumb(picture);
        }
    }
}

/// `None` if there is nothing to show, for which [`wrong`] has the reason.
pub fn render(icon: &str, is_dark: bool) -> Option<AnyElement> {
    let place = div().size(px(SIDE)).flex_shrink_0();
    let place = match read(icon) {
        Icon::Unknown => return None,
        Icon::Own(layers) => {
            let layer = |(path, tone): &(&'static str, Tone)| {
                let color: Hsla = hex_to_hsla(if is_dark { tone.0 } else { tone.1 });
                div().absolute().inset_0().child(svg_icon(*path, SIDE, color))
            };
            place.relative().children(layers.iter().map(layer))
        }
        Icon::Emoji(emoji) => {
            let place = place.flex().items_center().justify_center();
            place.text_size(px(SIDE * 0.82)).line_height(px(SIDE)).child(emoji.to_string())
        }
        Icon::Picture(picture) => match thumb_of(picture) {
            Some(Thumb::Missing) => return None,
            Some(Thumb::Ready(small)) => {
                let picture = img(ImageSource::Render(small.render)).size(px(SIDE)).rounded(px(7.0));
                place.child(picture.object_fit(ObjectFit::Cover))
            }
            // As wide as it will be, so nothing moves when it comes.
            Some(Thumb::Coming) | None => place.child(ask_for(picture)),
        },
    };
    Some(place.into_any_element())
}

/// Why an icon isn't shown, or while that isn't known what finds out.
pub fn wrong(icon: &str, lang: Lang) -> Result<Option<String>, AnyElement> {
    let (what, icon) = match read(icon) {
        Icon::Unknown => (tr(lang, "There is no icon named", "没有这个图标："), icon.trim()),
        Icon::Picture(picture) => match thumb_of(picture) {
            Some(Thumb::Missing) => (tr(lang, "Its icon can't be read:", "图标读不出来："), picture),
            Some(Thumb::Ready(_)) => return Ok(None),
            Some(Thumb::Coming) | None => return Err(ask_for(picture)),
        },
        Icon::Own(_) | Icon::Emoji(_) => return Ok(None),
    };
    Ok(Some(format!("{what}{}{icon}", tr(lang, " ", ""))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_an_emoji_and_a_file_are_told_apart() {
        for emoji in ["🦀", "❤️", "👩🏽‍💻", "🏳️‍🌈", "🇨🇳", "1️⃣", "☀️", "👨‍👩‍👧‍👦"] {
            assert!(matches!(read(emoji), Icon::Emoji(_)), "{emoji}");
        }
        for picture in ["~/Pictures/trip.png", "trip.jpg", "icons/trip", "/a/图 1.webp"] {
            assert!(matches!(read(picture), Icon::Picture(_)), "{picture}");
        }
        for unknown in ["", "rockets", "Rocket", "火箭", "🦀🦀", "🇨", "🦀 x", "1", "🏽"] {
            assert!(matches!(read(unknown), Icon::Unknown), "{unknown}");
        }
        assert!(matches!(read(" rocket "), Icon::Own(_)));
    }
}
