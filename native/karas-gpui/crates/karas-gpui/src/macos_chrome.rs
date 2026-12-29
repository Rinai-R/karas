//! macOS native platform polish:
//! - Application Dock icon (Karas feather PNG) & Dock unread badge (NSDockTile)
//! - Transparent-alpha menu bar status item (NSStatusBar + NSImage template)
//! - Native file picker dialog (NSOpenPanel) for Bot avatars and composer attachments
//! - Window screenshot capture via macOS `screencapture` / CGWindowID for real Metal GPU verification

#[cfg(target_os = "macos")]
mod imp {
    use std::sync::OnceLock;

    use objc2::rc::Retained;
    use objc2_core_graphics::{
        CGEvent, CGEventField, CGEventSource, CGEventSourceStateID, CGEventType,
    };
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage, NSStatusBar, NSStatusItem};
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
        set_dock_badge(0);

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
                    let tip = NSString::from_str(karas_core::APP_NAME);
                    button.setToolTip(Some(&tip));
                }
            }
            // Leak intentionally so macOS keeps the status bar item alive until process exit.
            let ptr = Retained::into_raw(item) as usize;
            let _ = TRAY_HOLD.set(SyncStatusItem(ptr));
        }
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
        let label = match count {
            0 if karas_core::STABLE => None,
            // Tells it from the Karas it runs beside.
            0 => Some("DEV".to_string()),
            count => Some(count.to_string()),
        };
        tile.setBadgeLabel(label.map(|label| NSString::from_str(&label)).as_deref());
    }

    /// Whether the ⌘C being handled comes from a selection toolbar such as Feishu's. Those
    /// press it themselves to read what was just selected, which would also replace the
    /// clipboard. Keys from a keyboard have no source process.
    pub fn is_toolbar_copy() -> bool {
        const AFTER_SELECTING_SECS: f64 = 1.0;
        let Some(mtm) = MainThreadMarker::new() else {
            return false;
        };
        let event = NSApplication::sharedApplication(mtm)
            .currentEvent()
            .and_then(|event| event.CGEvent());
        let source = CGEvent::integer_value_field(
            event.as_deref(),
            CGEventField::EventSourceUnixProcessID,
        );
        let since_release = CGEventSource::seconds_since_last_event_type(
            CGEventSourceStateID::HIDSystemState,
            CGEventType::LeftMouseUp,
        );
        source != 0 && since_release < AFTER_SELECTING_SECS
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    pub fn install_dock_and_tray_icons() {}
    pub fn open_external_path(_path: &str) {}
    pub fn set_dock_badge(_count: usize) {}
    pub fn is_toolbar_copy() -> bool {
        false
    }
}

pub use imp::{install_dock_and_tray_icons, is_toolbar_copy, open_external_path, set_dock_badge};
