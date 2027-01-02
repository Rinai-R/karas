//! What GPUI doesn't do with the clipboard: telling whether it took something, and a picture beside
//! the words.

use gpui::{App, ClipboardItem, ClipboardString};

#[cfg(target_os = "macos")]
mod imp {
    use objc2_app_kit::NSPasteboard;
    use objc2_foundation::{NSData, NSString};

    use super::*;

    pub fn copy_text(text: &str, cx: &App) -> bool {
        let board = NSPasteboard::generalPasteboard();
        let before = board.changeCount();
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        has_new_text(&board, before)
    }

    /// Whether text was put there since it was changed `before` times. What it says isn't read:
    /// macOS would ask the user whether Karas may.
    fn has_new_text(board: &NSPasteboard, before: isize) -> bool {
        let text = NSString::from_str("public.utf8-plain-text");
        board.changeCount() != before && board.types().is_some_and(|types| types.containsObject(&text))
    }

    pub fn copy_with_picture(text: ClipboardString, picture: &[u8], is_png: bool, cx: &App) {
        cx.write_to_clipboard(ClipboardItem { entries: vec![gpui::ClipboardEntry::String(text)] });
        // Tests have a clipboard of their own, and this would be the user's.
        if !cfg!(test) {
            add_picture(&NSPasteboard::generalPasteboard(), picture, is_png);
        }
    }

    /// GPUI drops the picture of an item that has text too.
    fn add_picture(to: &NSPasteboard, picture: &[u8], is_png: bool) {
        let kind = if is_png { "public.png" } else { "public.jpeg" };
        let data = NSData::with_bytes(picture);
        to.setData_forType(Some(&data), &NSString::from_str(kind));
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_pasteboard_has_new_text_only_once_it_took_some() {
            // Not the one the user copies to.
            let board = NSPasteboard::pasteboardWithUniqueName();
            let before = board.changeCount();
            assert!(!has_new_text(&board, before));
            board.clearContents();
            assert!(!has_new_text(&board, before), "it was only emptied");
            let text = NSString::from_str("public.utf8-plain-text");
            assert!(board.setString_forType(&NSString::from_str("a"), &text));
            assert!(has_new_text(&board, before));
            assert!(!has_new_text(&board, board.changeCount()), "that was there before");
            // SAFETY: It takes nothing and returns nothing, and the board isn't used afterwards.
            let () = unsafe { objc2::msg_send![&board, releaseGlobally] };
        }

        #[test]
        fn a_pasteboard_has_the_words_and_the_picture() {
            // One of its own, and not the user's.
            let board = NSPasteboard::pasteboardWithUniqueName();
            board.clearContents();
            let text = NSString::from_str("public.utf8-plain-text");
            assert!(board.setString_forType(&NSString::from_str("Notes"), &text));
            add_picture(&board, b"picture", true);
            assert_eq!(board.stringForType(&text).unwrap().to_string(), "Notes");
            let picture = board.dataForType(&NSString::from_str("public.png")).unwrap();
            assert_eq!(picture.to_vec(), b"picture");
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use gpui::{ClipboardEntry, Image, ImageFormat};

    use super::*;

    pub fn copy_text(text: &str, cx: &App) -> bool {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        cx.read_from_clipboard().and_then(|item| item.text()).as_deref() == Some(text)
    }

    /// On Linux GPUI gives other apps only the words.
    pub fn copy_with_picture(text: ClipboardString, picture: &[u8], is_png: bool, cx: &App) {
        let format = if is_png { ImageFormat::Png } else { ImageFormat::Jpeg };
        let picture = Image::from_bytes(format, picture.to_vec());
        let entries = vec![ClipboardEntry::String(text), ClipboardEntry::Image(picture)];
        cx.write_to_clipboard(ClipboardItem { entries });
    }
}

pub use imp::copy_with_picture;

/// Copies text and tells whether the clipboard took it, which GPUI doesn't.
#[cfg(not(test))]
pub use imp::copy_text;

/// Tests have a clipboard of their own.
#[cfg(test)]
pub fn copy_text(text: &str, cx: &App) -> bool {
    if !IS_STUCK.get() {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
    }
    cx.read_from_clipboard().and_then(|item| item.text()).as_deref() == Some(text)
}

#[cfg(test)]
thread_local! {
    /// Whether the clipboard takes nothing.
    pub static IS_STUCK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
