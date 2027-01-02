//! macOS native platform polish:
//! - Application Dock icon (Karas feather PNG) & Dock unread badge (NSDockTile)
//! - Transparent-alpha menu bar status item (NSStatusBar + NSImage template)
//! - Native file picker dialog (NSOpenPanel) for Bot avatars and composer attachments
//! - Window screenshot capture via macOS `screencapture` / CGWindowID for real Metal GPU verification

use std::cell::Cell;
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
mod imp {
    use std::cell::Cell;
    use std::ptr::NonNull;
    use std::sync::OnceLock;
    use std::time::{Duration, Instant};

    use block2::RcBlock;
    use gpui::{Pixels, Point, Window};
    use objc2::rc::Retained;
    use objc2_core_graphics::{CGEvent, CGEventField};
    use objc2::{AnyThread, MainThreadMarker, msg_send};
    use objc2_app_kit::{
        NSApplication, NSEventType, NSImage, NSMenuDidBeginTrackingNotification,
        NSMenuDidEndTrackingNotification, NSStatusBar, NSStatusItem, NSWorkspace,
    };
    use objc2_foundation::{NSData, NSNotification, NSNotificationCenter, NSSize, NSString};
    use crate::ui::assets::{app_icon_png, tray_template_png};

    // Keep NSStatusItem alive for the lifetime of the app.
    struct SyncStatusItem(#[allow(dead_code)] usize);
    static TRAY_HOLD: OnceLock<SyncStatusItem> = OnceLock::new();

    /// Whether the user asked macOS for less motion.
    pub fn wants_less_motion() -> bool {
        let workspace = NSWorkspace::sharedWorkspace();
        unsafe { msg_send![&*workspace, accessibilityDisplayShouldReduceMotion] }
    }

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

    /// Where the system draws the buttons of the window.
    pub fn place_window_buttons(window: &mut Window, at: Point<Pixels>) {
        window.set_traffic_light_position(at);
    }

    /// Hides Karas as ⌘H does in other apps, so whatever leads to an app brings its window back.
    /// False where there is no such thing.
    pub fn hide_app() -> bool {
        if let Some(mtm) = MainThreadMarker::new() {
            NSApplication::sharedApplication(mtm).hide(None);
        }
        true
    }

    thread_local! {
        static MENU_IS_OPEN: Cell<bool> = const { Cell::new(false) };
        static MENU_CLOSED: Cell<Option<Instant>> = const { Cell::new(None) };
    }

    /// Notes when a menu is open, for [`copy_signs`].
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

    /// Those of the copy being handled.
    pub fn copy_signs() -> Option<super::CopySigns> {
        let event = NSApplication::sharedApplication(MainThreadMarker::new()?).currentEvent();
        let key = event.filter(|event| event.r#type() == NSEventType::KeyDown);
        let source = CGEventField::EventSourceUnixProcessID;
        let closed = MENU_CLOSED.get().is_some_and(|at| at.elapsed() < Duration::from_secs(1));
        Some(super::CopySigns {
            key_is_posted: key
                .map(|key| CGEvent::integer_value_field(key.CGEvent().as_deref(), source) != 0),
            menu_in_use: MENU_IS_OPEN.get() || closed,
        })
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use gpui::{Pixels, Point, Window};

    pub fn place_window_buttons(_: &mut Window, _: Point<Pixels>) {}
    pub fn install_dock_and_tray_icons() {}
    pub fn wants_less_motion() -> bool {
        false
    }
    pub fn set_dock_badge(_count: usize) {}
    pub fn hide_app() -> bool {
        false
    }
    pub fn watch_menus() {}
    pub fn copy_signs() -> Option<super::CopySigns> {
        None
    }
}

pub use imp::{
    hide_app, install_dock_and_tray_icons, place_window_buttons, set_dock_badge, wants_less_motion, watch_menus,
};

/// What tells who asked for a copy.
#[derive(Clone, Copy)]
pub struct CopySigns {
    /// `None` if it wasn't a key. Those of a keyboard have no source process.
    pub key_is_posted: Option<bool>,
    /// A menu is open, or was a moment ago.
    pub menu_in_use: bool,
}

thread_local! {
    /// When the window last got a release of the left mouse button. It gets none of those in menus.
    pub static RELEASED: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Whether the copy being handled comes from a selection toolbar such as Feishu's, which reads what
/// was just selected that way and would replace the clipboard. It presses Copy in the menu bar
/// through accessibility, which opens no menu, and ⌘C if that fails.
pub fn is_toolbar_copy() -> bool {
    const AFTER_SELECTING: Duration = Duration::from_secs(1);
    let signs = imp::copy_signs();
    #[cfg(test)]
    let signs = COPY_SIGNS.get().or(signs);
    let by_app = |signs: CopySigns| signs.key_is_posted.unwrap_or(true) && !signs.menu_in_use;
    let just_selected = RELEASED.get().is_some_and(|at| at.elapsed() < AFTER_SELECTING);
    just_selected && signs.is_some_and(by_app)
}

/// Drops the ⌘C of selection toolbars before anything gets it.
pub fn ignore_toolbar_keys(cx: &mut gpui::App) {
    cx.intercept_keystrokes(|event, _, cx| {
        let ks = &event.keystroke;
        if ks.key == "c" && ks.modifiers.platform && is_toolbar_copy() {
            cx.stop_propagation();
        }
    })
    .detach();
}

#[cfg(test)]
thread_local! {
    /// Tests have no events of macOS.
    pub static COPY_SIGNS: Cell<Option<CopySigns>> = const { Cell::new(None) };
}
