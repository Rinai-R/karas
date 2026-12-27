use serde::{Deserialize, Serialize};

/// Supported UI languages for Karas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Lang {
    Zh,
    #[default]
    En,
}

/// Detects the active UI language from environment variables (`KARAS_LANG`,
/// `LC_ALL`, `LANG`). Values starting with `"zh"` map to [`Lang::Zh`]; values
/// starting with `"en"` or unset/other locales fall back to [`Lang::En`].
pub fn detect_lang() -> Lang {
    for key in ["KARAS_LANG", "LC_ALL", "LANG"] {
        if let Ok(val) = std::env::var(key)
            && let Some(lang) = parse_locale_hint(&val)
        {
            return lang;
        }
    }
    Lang::En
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
    }
}
