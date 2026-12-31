//! What HTML puts into a message besides words: pictures and pages.

use std::collections::HashMap;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Extent {
    Px(f32),
    /// Of the letters' size.
    Em(f32),
    /// Of the most a picture may take.
    Share(f32),
}

impl Extent {
    fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let digits = text.trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.');
        let value = digits.parse::<f32>().ok().filter(|value| *value > 0.0)?;
        match &text[digits.len()..] {
            "" | "px" => Some(Self::Px(value)),
            "%" | "vw" | "vh" => Some(Self::Share(value / 100.0)),
            "em" | "rem" => Some(Self::Em(value)),
            "ch" => Some(Self::Em(value / 2.0)),
            _ => None,
        }
    }

    pub fn px(self, most: f32, font_size: f32) -> f32 {
        match self {
            Self::Px(value) => value,
            Self::Em(value) => value * font_size,
            Self::Share(share) => share * most,
        }
    }
}

pub fn is_line_break_tag(html: &str) -> bool {
    html.trim()
        .strip_prefix('<')
        .and_then(|t| t.strip_suffix('>'))
        .is_some_and(|t| t.trim_end_matches('/').trim().eq_ignore_ascii_case("br"))
}

/// What a tag of HTML puts into a message.
pub enum Embed {
    Image { src: String, alt: String, width: Option<Extent>, height: Option<Extent> },
    /// An `<iframe>`, which is only linked.
    Page { url: String, title: String },
}

pub enum TagRead {
    /// With how long the tag is.
    Embed(Embed, usize),
    /// The text ends within it.
    Unfinished,
    Other,
}

/// Reads the `<img>` or `<iframe>` that `html` starts with.
pub fn read_embed(html: &str) -> TagRead {
    let Some(inner) = html.strip_prefix('<') else { return TagRead::Other };
    let name = &inner[..inner.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(inner.len())];
    let is = |tag: &str| name.eq_ignore_ascii_case(tag);
    if !is("img") && !is("iframe") {
        let begun = !name.is_empty() && name.len() == inner.len();
        let begins = |tag: &str| tag.starts_with(&name.to_ascii_lowercase());
        return if begun && (begins("img") || begins("iframe")) { TagRead::Unfinished } else { TagRead::Other };
    }
    let mut rest = &inner[name.len()..];
    if !rest.is_empty() && !rest.starts_with(|c: char| c.is_whitespace() || "/>".contains(c)) {
        return TagRead::Other;
    }
    let mut said: HashMap<String, String> = HashMap::new();
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.is_empty() {
            return TagRead::Unfinished;
        }
        if let Some(after) = rest.strip_prefix('>') {
            let mut take = |key: &str| said.remove(key).unwrap_or_default();
            let (src, title) = (take("src").trim().to_string(), take("title"));
            let embed = if is("img") {
                let alt = Some(take("alt")).filter(|alt| !alt.is_empty()).unwrap_or(title);
                let [width, height] = ["width", "height"].map(|key| Extent::read(&take(key)));
                Embed::Image { src, alt, width, height }
            } else {
                let title = Some(title).filter(|title| !title.trim().is_empty());
                Embed::Page { title: title.unwrap_or_else(|| src.clone()), url: src }
            };
            return TagRead::Embed(embed, html.len() - after.len());
        }
        let in_key = |c: char| c.is_ascii_alphanumeric() || "-_:.@".contains(c);
        let (key, after) = rest.split_at(rest.find(|c| !in_key(c)).unwrap_or(rest.len()));
        if key.is_empty() {
            return TagRead::Other;
        }
        rest = after;
        let mut value = "";
        if let Some(after) = rest.trim_start().strip_prefix('=') {
            let after = after.trim_start();
            let quote = after.chars().next().filter(|c| "\"'".contains(*c));
            let end = match quote {
                Some(quote) => after[1..].find(quote).map(|at| at + 1),
                None => after.find(|c: char| c.is_whitespace() || c == '>'),
            };
            let Some(end) = end else { return TagRead::Unfinished };
            let skip = usize::from(quote.is_some());
            (value, rest) = (&after[skip..end], &after[end + skip..]);
        }
        said.entry(key.to_ascii_lowercase()).or_insert_with(|| plain_html(value));
    }
}

/// An attribute's value without entities.
fn plain_html(value: &str) -> String {
    let marks = [("&quot;", "\""), ("&#39;", "'"), ("&apos;", "'"), ("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")];
    marks.iter().fold(value.to_string(), |text, (entity, mark)| text.replace(entity, mark))
}

pub enum HtmlPart {
    Words(String),
    Embed(Embed),
}

/// How long the tags are that `text` starts with, if they embed something and nothing else is on
/// their lines. Among words, a tag in what another session sends is part of what it says or of a
/// log.
pub fn embeds_alone(text: &str) -> Option<usize> {
    let mut rest = text;
    while !rest.is_empty() && !rest.starts_with(['\n', '\r']) {
        let TagRead::Embed(embed, len) = read_embed(rest) else { return None };
        rest = &rest[len..];
        let url = match embed {
            Embed::Image { src, .. } => src,
            Embed::Page { url, .. } => {
                rest = rest.strip_prefix("</iframe>").unwrap_or(rest);
                url
            }
        };
        if url.is_empty() {
            return None;
        }
        rest = rest.trim_start_matches([' ', '\t']);
    }
    Some(text.len() - rest.len()).filter(|len| *len > 0)
}

/// The part of a line after the marks of the list items it begins.
pub fn after_list_marks(mut line: &str) -> &str {
    loop {
        let digits = line.trim_start_matches(|c: char| c.is_ascii_digit());
        let rest = if digits.len() < line.len() {
            digits.strip_prefix(['.', ')'])
        } else {
            line.strip_prefix(['-', '*', '+'])
        };
        match rest.filter(|rest| rest.starts_with([' ', '\t'])) {
            Some(rest) => line = rest.trim_start(),
            None => return line,
        }
    }
}

/// What a block of HTML shows, without its other tags. `None` if it embeds nothing.
pub fn read_html_block(html: &str) -> Option<Vec<HtmlPart>> {
    let (mut parts, mut words, mut rest) = (Vec::new(), String::new(), html);
    let mut embeds = false;
    while let Some(at) = rest.find('<') {
        words.push_str(&rest[..at]);
        rest = &rest[at..];
        if rest.starts_with("<!--") {
            rest = rest.split_once("-->").map_or("", |(_, after)| after);
            continue;
        }
        match read_embed(rest) {
            TagRead::Embed(embed, len) => {
                embeds = true;
                parts.push(HtmlPart::Words(std::mem::take(&mut words)));
                parts.push(HtmlPart::Embed(embed));
                rest = &rest[len..];
            }
            TagRead::Unfinished => rest = "",
            TagRead::Other => {
                let is_tag = rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/');
                let end = rest.find('>').filter(|_| is_tag).map_or(1, |end| end + 1);
                match &rest[..end] {
                    "<" => words.push('<'),
                    tag if is_line_break_tag(tag) => words.push_str("  \n"),
                    _ => {}
                }
                rest = &rest[end..];
            }
        }
    }
    words.push_str(rest);
    parts.push(HtmlPart::Words(words));
    embeds.then_some(parts)
}

/// The pictures a message shows, as it refers to them. Those on the web aren't among them, and
/// neither is what stands in code.
pub fn pictures_in(text: &str) -> Vec<String> {
    let begins = |tag: &[u8]| text.as_bytes().windows(tag.len()).any(|w| w.eq_ignore_ascii_case(tag));
    let mut found: Vec<String> = Vec::new();
    if !text.contains("![") && !begins(b"<img") {
        return found;
    }
    let mut add = |src: String| {
        if !is_web(&src) && !src.is_empty() && !found.contains(&src) {
            found.push(src);
        }
    };
    let mut html = String::new();
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_MATH;
    for event in Parser::new_ext(text, opts) {
        match event {
            Event::Start(Tag::Image { dest_url, .. }) => add(dest_url.into_string()),
            Event::InlineHtml(tag) => {
                if let TagRead::Embed(Embed::Image { src, .. }, _) = read_embed(&tag) {
                    add(src);
                }
            }
            Event::Start(Tag::HtmlBlock) => html.clear(),
            Event::Html(line) => html.push_str(&line),
            Event::End(TagEnd::HtmlBlock) => {
                for part in read_html_block(&html).into_iter().flatten() {
                    match part {
                        HtmlPart::Embed(Embed::Image { src, .. }) => add(src),
                        HtmlPart::Embed(Embed::Page { .. }) => {}
                        // Shown as Markdown, too.
                        HtmlPart::Words(words) => pictures_in(&words).into_iter().for_each(&mut add),
                    }
                }
            }
            _ => {}
        }
    }
    found
}

/// The same for what another session sent, where only tags that stand alone show something.
pub fn pictures_in_letter(text: &str) -> Vec<String> {
    let mut shown = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let line = &rest[..rest.find('\n').map_or(rest.len(), |at| at + 1)];
        let start = line.len() - after_list_marks(line.trim_start_matches([' ', '\t', '>'])).len();
        let alone = embeds_alone(&rest[start..]).filter(|_| !line.starts_with([' ', '\t']));
        let len = match alone {
            Some(len) => {
                shown.push_str(&rest[..start + len]);
                start + len
            }
            None => {
                shown.push_str(&line.replace('<', "("));
                line.len()
            }
        };
        rest = &rest[len..];
    }
    pictures_in(&shown)
}

pub fn is_web(src: &str) -> bool {
    let begins = |with: &str| src.get(..with.len()).is_some_and(|s| s.eq_ignore_ascii_case(with));
    begins("http://") || begins("https://")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pictures_that_show_are_found() {
        let text = "![a](/a.png) and ![b](https://x.dev/b.png)\n\n<p>\n<img src='c d.png'>\n![d](d.png)\n</p>\n\n\
            - x <IMG src=\"~/e.png\" />\n\n`![f](f.png)` `<img src=\"g.png\">`\n\n```\n![h](h.png)\n<img src=\"i.png\">\n```\n\n\
            <!-- <img src=\"j.png\"> -->\n\n![a again](/a.png) [k](k.png) <img src=\"l.png\"";
        assert_eq!(pictures_in(text), ["/a.png", "c d.png", "d.png", "~/e.png"]);
    }

    #[test]
    fn a_letter_only_shows_tags_that_stand_alone() {
        let text = "<foo>\n![a](/a.png)\n<img src=\"b.png\"> <img src=\"c.png\">\nLook:\n<img\n  src=\"d.png\"\n/>\n\
            - <img src=\"e.png\">\n\nwarn: <img src=\"f.png\"> has no alt\n  <img src=\"g.png\">\n12 <img src=\"l.png\">\n\
            <p><img src=\"h.png\"></p>\n\n```\n<img src=\"i.png\">\n```\n<img src=\"https://x.dev/j.png\">\n<img src=\"k.png";
        assert_eq!(pictures_in_letter(text), ["/a.png", "b.png", "c.png", "d.png", "e.png"]);
    }
}
