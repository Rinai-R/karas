//! macOS native platform polish:
//! - Application Dock icon (Karas feather PNG) & Dock unread badge (NSDockTile)
//! - Transparent-alpha menu bar status item (NSStatusBar + NSImage template)
//! - Native file picker dialog (NSOpenPanel) for Bot avatars and composer attachments
//! - Window screenshot capture via macOS `screencapture` / CGWindowID for real Metal GPU verification

#[cfg(target_os = "macos")]
mod imp {
    use std::cell::Cell;
    use std::ptr::NonNull;
    use std::sync::OnceLock;
    use std::time::{Duration, Instant};

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2_core_graphics::{
        CGEvent, CGEventField, CGEventSource, CGEventSourceStateID, CGEventType,
    };
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{
        NSApplication, NSEvent, NSEventType, NSImage, NSMenuDidBeginTrackingNotification,
        NSMenuDidEndTrackingNotification, NSStatusBar, NSStatusItem,
    };
    use objc2_foundation::{NSData, NSNotification, NSNotificationCenter, NSSize, NSString};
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
        let event = NSApplication::sharedApplication(mtm).currentEvent();
        let since_release = CGEventSource::seconds_since_last_event_type(
            CGEventSourceStateID::HIDSystemState,
            CGEventType::LeftMouseUp,
        );
        event.is_some_and(|event| is_posted(&event)) && since_release < AFTER_SELECTING_SECS
    }

    /// Whether another process made this key press. Those of a keyboard have no source process.
    fn is_posted(event: &NSEvent) -> bool {
        let event = event.CGEvent();
        let source = CGEventField::EventSourceUnixProcessID;
        CGEvent::integer_value_field(event.as_deref(), source) != 0
    }

    thread_local! {
        static MENU_IS_OPEN: Cell<bool> = const { Cell::new(false) };
        static MENU_CLOSED: Cell<Option<Instant>> = const { Cell::new(None) };
    }

    /// Notes when a menu is open, for [`is_asked_by_app`].
    pub fn watch_menus() {
        let center = NSNotificationCenter::defaultCenter();
        let opened = RcBlock::new(|_: NonNull<NSNotification>| MENU_IS_OPEN.set(true));
        let closed = RcBlock::new(|_: NonNull<NSNotification>| {
            MENU_IS_OPEN.set(false);
            MENU_CLOSED.set(Some(Instant::now()));
        });
        // SAFETY: menus are only open on the main thread, where this is called too.
        unsafe {
            for (name, block) in [
                (NSMenuDidBeginTrackingNotification, &opened),
                (NSMenuDidEndTrackingNotification, &closed),
            ] {
                center.addObserverForName_object_queue_usingBlock(Some(name), None, None, block);
            }
        }
    }

    /// Whether the copy being handled was asked for by another app, not by the person. Feishu's
    /// selection toolbar presses Copy in the menu bar through accessibility, which opens no menu,
    /// and ⌘C only if that fails.
    pub fn is_asked_by_app() -> bool {
        const AFTER_CLOSING: Duration = Duration::from_secs(1);
        let Some(mtm) = MainThreadMarker::new() else {
            return false;
        };
        match NSApplication::sharedApplication(mtm).currentEvent() {
            Some(event) if event.r#type() == NSEventType::KeyDown => is_posted(&event),
            _ => {
                let closed = MENU_CLOSED.get().is_some_and(|at| at.elapsed() < AFTER_CLOSING);
                !MENU_IS_OPEN.get() && !closed
            }
        }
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
    pub fn watch_menus() {}
    pub fn is_asked_by_app() -> bool {
        false
    }
}

#[cfg(not(test))]
pub use imp::is_asked_by_app;
pub use imp::{
    install_dock_and_tray_icons, is_toolbar_copy, open_external_path, set_dock_badge, watch_menus,
};

#[cfg(test)]
thread_local! {
    /// Tests have no events of macOS.
    pub static ASKED_BY_APP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub fn is_asked_by_app() -> bool {
    ASKED_BY_APP.get() || imp::is_asked_by_app()
}
