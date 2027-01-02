use std::fmt;

use serde::{Deserialize, Serialize};

/// Supported UI languages for Karas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Lang {
    Zh,
    #[default]
    En,
}

/// The language of a `language` setting: `zh` or `en`, anything else the system's.
pub fn resolve_lang(setting: &str) -> Lang {
    parse_locale_hint(setting).unwrap_or_else(detect_lang)
}

/// The language the system is set to, or `KARAS_LANG` over it. An app opened from Finder has no
/// `LANG`, so this asks the system itself. English for a language Karas doesn't have.
pub fn detect_lang() -> Lang {
    std::env::var("KARAS_LANG")
        .ok()
        .and_then(|v| parse_locale_hint(&v))
        .or_else(|| parse_locale_hint(&sys_locale::get_locale()?))
        .unwrap_or_default()
}

fn parse_locale_hint(raw: &str) -> Option<Lang> {
    let normalized = raw.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return None;
    }
    if normalized.starts_with("zh") {
        Some(Lang::Zh)
    } else if normalized.starts_with("en") {
        Some(Lang::En)
    } else {
        None
    }
}

/// Returns the localized string matching `lang`.
#[inline]
pub fn tr(lang: Lang, en: &'static str, zh: &'static str) -> &'static str {
    match lang {
        Lang::Zh => zh,
        Lang::En => en,
    }
}

/// What went wrong, in English and Chinese. Logs and the command line have it in English.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trouble(pub &'static str, pub &'static str);

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Trouble {}

/// What went wrong, and with what, which is only known then and follows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TroubleWith(pub Trouble, pub String);

impl TroubleWith {
    pub fn in_lang(&self, lang: Lang) -> String {
        format!("{} {}", tr(lang, self.0.0, self.0.1), self.1)
    }
}

impl fmt::Display for TroubleWith {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.in_lang(Lang::En))
    }
}

impl std::error::Error for TroubleWith {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tr_selects_expected_language() {
        assert_eq!(tr(Lang::En, "Settings", "设置"), "Settings");
        assert_eq!(tr(Lang::Zh, "Settings", "设置"), "设置");
    }

    #[test]
    fn parse_locale_hints() {
        assert_eq!(parse_locale_hint("zh_CN.UTF-8"), Some(Lang::Zh));
        assert_eq!(parse_locale_hint("ZH-Hant"), Some(Lang::Zh));
        assert_eq!(parse_locale_hint("en_US.UTF-8"), Some(Lang::En));
        assert_eq!(parse_locale_hint("  "), None);
        assert_eq!(parse_locale_hint("C"), None);
        // The setting's own default leaves it to the system.
        assert_eq!(parse_locale_hint("system"), None);
    }
}
