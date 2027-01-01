//! The animals a bot can have as its picture, drawn by Orca (MIT, see LICENSE). Each is see-through
//! around the animal and lies on a tile of the bot's color.

use gpui::{AnyElement, Hsla, ImageSource, Rgba, div, img, prelude::*, px};

use crate::content::image_cache::load_square;

macro_rules! art {
    ($($id:literal),* $(,)?) => {
        /// The picture, and the light rim that goes behind it on a dark tile.
        fn art(id: &str) -> Option<(&'static [u8], &'static [u8])> {
            match id {
                $($id => Some((
                    include_bytes!(concat!("../../../../assets/mascots/", $id, ".webp")),
                    include_bytes!(concat!("../../../../assets/mascots/", $id, "-rim.webp")),
                )),)*
                _ => None,
            }
        }
    };
}

art!(
    "A1", "B1", "D1", "E1", "F1", "G1", "H1", "H2", "I1", "J1", "K2", "L2", "M1", "N1", "O1", "P3",
    "Q1", "R3", "S2", "T1",
);

/// How round the corners of a bot's picture are.
pub fn corner(size: f32) -> f32 {
    size / 4.0
}

/// `None` if there is no such animal.
pub fn render_mascot(id: &str, color: Hsla, size: f32) -> Option<AnyElement> {
    let (picture, rim) = art(id)?;
    let layer = |name: &str, bytes| {
        // Twice as many pixels as points, as Retina screens have.
        let side = (size * 2.0).round() as u32;
        let image = load_square(&format!("mascot:{id}:{name}"), bytes, side)?;
        let image = img(ImageSource::Render(image.render));
        Some(image.absolute().inset_0().size(px(size)).rounded(px(corner(size))))
    };
    let tile = div()
        .relative()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(corner(size)))
        .overflow_hidden()
        .bg(color)
        .when(is_dark(color), |d| d.children(layer("rim", rim)))
        .children(layer("picture", picture));
    Some(tile.into_any_element())
}

/// A dark animal would sink into it.
fn is_dark(color: Hsla) -> bool {
    let linear = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    let Rgba { r, g, b, .. } = color.into();
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b) < 0.18
}

#[cfg(test)]
mod tests {
    use super::*;
    use karas_core::bots::workspace::BOT_MASCOTS;

    #[test]
    fn every_animal_to_choose_from_can_be_drawn() {
        for id in BOT_MASCOTS {
            let (picture, rim) = art(id).unwrap();
            for bytes in [picture, rim] {
                assert_eq!(load_square(&format!("test:{id}:{}", bytes.len()), bytes, 40).unwrap().width, 40);
            }
        }
    }
}
