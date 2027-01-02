//! What was marked on a page, in the page's own words. A page may say what it likes, so each of them
//! is cut to one short line, and none gets into what the user says.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::DRAWN_OVER;

/// What the page says of what was marked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Thing {
    pub tag: String,
    pub text: String,
    pub selector: String,
    pub source: String,
    pub html: String,
    /// It was drawn over, not tapped.
    pub drawn: bool,
}

impl Thing {
    /// Where that is, for whoever looks for it in the code.
    pub fn place(&self) -> String {
        let (tag, text) = (one_line(&self.tag, 60), one_line(&self.text, 120));
        let over = if self.drawn { DRAWN_OVER } else { "" };
        let parts = [
            if text.is_empty() { format!("{over}{tag}") } else { format!("{over}{tag} “{text}”") },
            one_line(&self.selector, 300),
            one_line(&self.source, 200),
            one_line(&self.html, 300),
        ];
        parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")
    }
}

/// Words of a page, without what could make them look like more than that.
pub fn one_line(words: &str, most: usize) -> String {
    static OUR_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)karas-review").expect("valid regex"));
    // Some turn the direction of what follows.
    let turns = |c: char| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    // Enough for `most`, however long it is.
    let words = words.chars().take(most * 4).filter(|c| !turns(*c));
    let words: String = words.map(|c| if c.is_control() { ' ' } else { c }).collect();
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let words: String = words.chars().take(most).collect();
    OUR_TAG.replace_all(words.trim_end(), "karas review").into_owned()
}

/// How a page is called in a message: its address, and how wide it was.
pub fn page_name(url: &str, width: f64) -> String {
    format!("{} · {} px", one_line(url, 300), width.round())
}

/// What a page says of itself while it is marked up, as `markup-page.ts` has it. All of it may be
/// made up: it is only good for where a mark is drawn, and as the page's own words.
#[derive(Debug, Clone, PartialEq)]
pub enum PageSays {
    /// It was just loaded, and has to be told of the marks.
    Started,
    /// The answer to a question, by its number.
    Found(u64, Option<Box<Found>>),
    /// Where the things of the marks are now. There is no place for those that aren't there.
    Places(HashMap<String, Option<PlaceOn>>),
    /// What the pointer is on, and what that is called.
    Pointed(Option<(String, PlaceOn)>),
}

/// Something of the page, and where it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub thing: Thing,
    pub signs: Value,
    pub place: PlaceOn,
}

/// Where something is on the part of the page that is seen, in points.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct PlaceOn {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl PlaceOn {
    fn is_sane(&self) -> bool {
        let all = [self.x, self.y, self.width, self.height];
        all.iter().all(|side| side.abs() < 1.0e7) && self.width >= 0.0 && self.height >= 0.0
    }
}

/// The longest that is listened to. A hundred marks say less.
const LONGEST: usize = 200_000;

impl PageSays {
    pub fn read(said: &str) -> Option<Self> {
        #[derive(Deserialize)]
        struct Raw {
            started: Option<String>,
            ask: Option<u64>,
            #[serde(default)]
            found: Option<RawFound>,
            places: Option<HashMap<String, Option<PlaceOn>>>,
            #[serde(default, deserialize_with = "some")]
            pointed: Option<Option<Pointed>>,
        }
        #[derive(Deserialize)]
        struct Pointed {
            tag: String,
            place: PlaceOn,
        }
        #[derive(Deserialize)]
        struct RawFound {
            selector: String,
            tag: String,
            text: String,
            html: String,
            source: String,
            place: PlaceOn,
            #[serde(default)]
            signs: Value,
        }
        /// Tells `null` from nothing.
        fn some<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Option<Pointed>>, D::Error> {
            Option::deserialize(from).map(Some)
        }
        if said.len() > LONGEST {
            return None;
        }
        let raw: Raw = serde_json::from_str(said).ok()?;
        if raw.started.is_some() {
            return Some(Self::Started);
        }
        if let Some(pointed) = raw.pointed {
            let pointed = pointed.filter(|on| on.place.is_sane());
            return Some(Self::Pointed(pointed.map(|on| (one_line(&on.tag, 60), on.place))));
        }
        if let Some(mut places) = raw.places {
            places.values_mut().for_each(|place| *place = place.filter(PlaceOn::is_sane));
            return Some(Self::Places(places));
        }
        let found = raw.found.filter(|found| found.place.is_sane());
        let found = found.map(|RawFound { selector, tag, text, html, source, place, signs }| {
            let selector = selector.chars().take(300).collect();
            let thing = Thing { tag: one_line(&tag, 60), text: one_line(&text, 120), selector, source, html, drawn: false };
            Box::new(Found { thing, signs, place })
        });
        Some(Self::Found(raw.ask?, found))
    }
}

/// An address without a place within its page, which some pages change as they scroll. Others have
/// their own pages after the `#`.
pub fn without_anchor(url: &str) -> &str {
    match url.split_once('#') {
        Some((page, anchor)) if !anchor.starts_with(['/', '!']) => page,
        _ => url,
    }
}

/// What a mark is on, so that it can be found on the page again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OnPage {
    pub thing: Thing,
    /// What the page knows it by, which only the page reads.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub signs: Value,
    /// Where it was in the picture, in points: left, top, width and height.
    pub at: [f32; 4],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_page_says_is_only_taken_if_it_makes_sense() {
        let found = |place: &str| {
            format!(r#"{{"ask":3,"found":{{"selector":"a","tag":"a\nb","text":"Buy","html":"<a>","source":"","place":{place},"signs":{{"own":"Buy"}}}}}}"#)
        };
        let here = r#"{"x":1,"y":2,"width":3,"height":4,"scale":1}"#;
        let Some(PageSays::Found(3, Some(one))) = PageSays::read(&found(here)) else { panic!() };
        assert_eq!((one.thing.tag.as_str(), one.place.height, &one.signs["own"]), ("a b", 4.0, &"Buy".into()));
        for place in [r#"{"x":1e30,"y":2,"width":3,"height":4}"#, r#"{"x":1,"y":2,"width":-3,"height":4}"#] {
            assert_eq!(PageSays::read(&found(place)), Some(PageSays::Found(3, None)), "{place}");
        }
        let places = PageSays::read(&format!(r#"{{"places":{{"a":null,"b":{here},"c":{{"x":-1e9,"y":0,"width":1,"height":1}}}}}}"#));
        let Some(PageSays::Places(places)) = places else { panic!() };
        assert_eq!((places["a"], places["b"].map(|on| on.x), places["c"]), (None, Some(1.0), None));
        assert_eq!(PageSays::read(r#"{"started":"http://x/"}"#), Some(PageSays::Started));
        assert_eq!(PageSays::read(r#"{"pointed":null}"#), Some(PageSays::Pointed(None)));
        for bad in ["", "null", "[]", "{}", r#"{"found":null}"#, r#"{"places":{"a":1}}"#, &"x".repeat(LONGEST + 1)] {
            assert_eq!(PageSays::read(bad), None, "{}", &bad[..bad.len().min(40)]);
        }
    }

    #[test]
    fn a_place_within_a_page_is_still_that_page() {
        let all = ["a/#prices", "a/?b=1#x", "a/#/cart", "a/#!cart", "a/"].map(without_anchor);
        assert_eq!(all, ["a/", "a/?b=1", "a/#/cart", "a/#!cart", "a/"]);
    }
}
