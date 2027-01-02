//! What the system shows text in, and whether that does for what Karas shows.

/// The family of the system's own font.
#[cfg(target_os = "linux")]
pub fn of_system() -> &'static str {
    use std::sync::LazyLock;
    // GPUI has one in mind that hardly any desktop comes with, and takes any other without it.
    static FAMILY: LazyLock<String> = LazyLock::new(|| {
        let asked = karas_core::platform::command("fc-match").args(["-f", "%{family[0]}", "sans-serif"]).output();
        let family = asked.map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string()).unwrap_or_default();
        if family.is_empty() { "DejaVu Sans".to_string() } else { family }
    });
    &FAMILY
}

#[cfg(not(target_os = "linux"))]
pub fn of_system() -> &'static str {
    ".SystemUIFont"
}

/// What to say if Chinese would show as boxes, and so in English. The other systems come with a font
/// for it.
#[cfg(target_os = "linux")]
pub fn lacks_chinese() -> Option<&'static str> {
    /// How `fc-list` ends if it finds none.
    const NONE: i32 = 1;
    let looked = karas_core::platform::command("fc-list").args(["-q", ":lang=zh"]).status();
    looked.is_ok_and(|status| status.code() == Some(NONE)).then_some(
        "No font with Chinese characters is installed, so they show as boxes. Install one, such as Noto Sans CJK, \
         and open Karas again.",
    )
}

#[cfg(not(target_os = "linux"))]
pub fn lacks_chinese() -> Option<&'static str> {
    None
}
