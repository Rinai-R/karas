//! Whether the fonts of the system do for what Karas shows.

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
