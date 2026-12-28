//! macOS native platform polish:
//! - Application Dock icon (Karas feather PNG) & Dock unread badge (NSDockTile)
//! - Transparent-alpha menu bar status item (NSStatusBar + NSImage template)
//! - Native file picker dialog (NSOpenPanel) for Bot avatars and composer attachments
//! - Desktop notifications via non-blocking `osascript`
//! - Window screenshot capture via macOS `screencapture` / CGWindowID for real Metal GPU verification

#[cfg(target_os = "macos")]
mod imp {
    use std::path::PathBuf;
    use std::sync::OnceLock;

    use objc2::rc::Retained;
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage, NSOpenPanel, NSStatusBar, NSStatusItem};
    use objc2_foundation::{NSData, NSSize, NSString};

    use crate::assets::{app_icon_png, tray_template_png};

    // Keep NSStatusItem alive for the lifetime of the app.
    struct SyncStatusItem(#[allow(dead_code)] usize);
    static TRAY_HOLD: OnceLock<SyncStatusItem> = OnceLock::new();
    pub fn install_dock_and_tray_icons() {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let app = NSApplication::sharedApplication(mtm);

        // 1. Set Dock icon from embedded Karas feather PNG.
        let png = app_icon_png();
        let data = NSData::with_bytes(png);
        if let Some(img) = NSImage::initWithData(NSImage::alloc(), &data) {
            // SAFETY: setApplicationIconImage accepts Option<&NSImage> on main thread.
            unsafe {
                app.setApplicationIconImage(Some(&img));
            }
        }

        // 2. Install transparent-alpha Karas feather template icon in macOS menu bar.
        if TRAY_HOLD.get().is_none() {
            let status_bar = NSStatusBar::systemStatusBar();
            let item: Retained<NSStatusItem> = status_bar.statusItemWithLength(-1.0); // NSVariableStatusItemLength
            if let Some(button) = item.button(mtm) {
                let tray_data = NSData::with_bytes(tray_template_png());
                if let Some(tray_img) = NSImage::initWithData(NSImage::alloc(), &tray_data) {
                    tray_img.setSize(NSSize::new(18.0, 18.0));
                    tray_img.setTemplate(true);
                    button.setImage(Some(&tray_img));
                    let tip = NSString::from_str("Karas");
                    button.setToolTip(Some(&tip));
                }
            }
            // Leak intentionally so macOS keeps the status bar item alive until process exit.
            let ptr = Retained::into_raw(item) as usize;
            let _ = TRAY_HOLD.set(SyncStatusItem(ptr));
        }
    }

    pub fn pick_local_file(images_only: bool, multiple: bool) -> Vec<PathBuf> {
        let Some(mtm) = MainThreadMarker::new() else {
            return vec![];
        };
        let panel = NSOpenPanel::openPanel(mtm);
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(false);
        panel.setAllowsMultipleSelection(multiple);
        if images_only {
            // Leave filter broad enough for png/jpg/webp/gif on all macOS SDK versions.
            let title = NSString::from_str("Select Image");
            panel.setTitle(Some(&title));
        }
        let resp = panel.runModal();
        if resp != 1 {
            return vec![];
        }
        let urls = panel.URLs();
        let mut out = Vec::new();
        for url in urls.iter() {
            if let Some(path) = url.path() {
                out.push(PathBuf::from(path.to_string()));
            }
        }
        out
    }

    pub fn open_external_path(path: &str) {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }

    pub fn set_dock_badge(count: usize) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let app = NSApplication::sharedApplication(mtm);
        let tile = app.dockTile();
        if count > 0 {
            let label = NSString::from_str(&count.to_string());
            tile.setBadgeLabel(Some(&label));
        } else {
            tile.setBadgeLabel(None);
        }
    }

    pub(super) fn escape_applescript_string(input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        let mut chars = input.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                '\\' => out.push_str("\\\\"),
                '"' => out.push_str("\\\""),
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    out.push(' ');
                }
                '\n' => out.push(' '),
                _ => out.push(ch),
            }
        }
        out
    }

    pub fn post_desktop_notification(title: &str, subtitle: &str, body: &str) {
        use std::process::{Command, Stdio};

        let escaped_body = escape_applescript_string(body);
        let escaped_title = escape_applescript_string(title);
        let script = if subtitle.trim().is_empty() {
            format!("display notification \"{escaped_body}\" with title \"{escaped_title}\"")
        } else {
            let escaped_subtitle = escape_applescript_string(subtitle);
            format!(
                "display notification \"{escaped_body}\" with title \"{escaped_title}\" subtitle \"{escaped_subtitle}\""
            )
        };

        // Spawn on a detached thread so `osascript` never blocks the UI thread
        // and the child process is cleanly reaped.
        let _ = std::thread::Builder::new()
            .name("karas-notify".into())
            .spawn(move || {
                let _ = Command::new("osascript")
                    .arg("-e")
                    .arg(&script)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            });
    }

}

#[cfg(not(target_os = "macos"))]
mod imp {
    use std::path::PathBuf;
    pub fn install_dock_and_tray_icons() {}
    pub fn pick_local_file(_images_only: bool, _multiple: bool) -> Vec<PathBuf> {
        vec![]
    }
    pub fn open_external_path(_path: &str) {}
    pub fn set_dock_badge(_count: usize) {}
    pub fn post_desktop_notification(_title: &str, _subtitle: &str, _body: &str) {}
}

pub use imp::{
    install_dock_and_tray_icons, open_external_path, pick_local_file,
    post_desktop_notification, set_dock_badge,
};

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::imp::escape_applescript_string;

    #[test]
    fn escapes_applescript_quotes_backslashes_and_newlines() {
        assert_eq!(
            escape_applescript_string("hello \"world\"\nline\\two\r\nthree\rfour"),
            "hello \\\"world\\\" line\\\\two three four"
        );
    }
}
