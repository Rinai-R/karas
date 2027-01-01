//! Formulas and diagrams that a phone has drawn here, as it has nothing to draw them with. It only
//! gets pixels: no script, link or file that a source names reaches it.

use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::Value;

use crate::system::i18n::Trouble;

const CANT: Trouble = Trouble("this can't be drawn", "这个画不出来");

/// As `LONGEST` in the phone's `sketches.ts`.
const LONGEST: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SketchKind {
    Math,
    Mermaid,
    Svg,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Sketch {
    pub kind: SketchKind,
    pub source: String,
    pub dark: bool,
    /// The colours of the text and of what is behind it, as `#rrggbb`.
    pub ink: String,
    pub ground: String,
    /// How large the letters of a formula are, in points.
    pub size: f32,
    /// How many pixels a point has.
    pub scale: f32,
}

/// Draws a sketch as a PNG, if it can be read.
pub type Draw = Arc<dyn Fn(&Sketch) -> Option<Vec<u8>> + Send + Sync>;

impl Sketch {
    /// Anyone may have written the source, and the rest comes from the phone.
    pub(super) fn read(params: &Value) -> Result<Self> {
        let mut sketch: Self = serde_json::from_value(params.clone()).context("not a sketch")?;
        let is_color = |color: &str| {
            color.strip_prefix('#').is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        };
        ensure!(is_color(&sketch.ink) && is_color(&sketch.ground), "not a color");
        ensure!(sketch.source.encode_utf16().count() <= LONGEST, CANT);
        sketch.size = sketch.size.clamp(8.0, 64.0);
        sketch.scale = sketch.scale.clamp(1.0, 8.0);
        Ok(sketch)
    }

    pub(super) fn draw(&self, draw: &Draw) -> Result<Vec<u8>> {
        Ok(draw(self).ok_or(CANT)?)
    }
}
