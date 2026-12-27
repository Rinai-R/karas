//! macOS native platform polish:
//! - Application Dock icon (Karas feather PNG)
//! - Transparent-alpha menu bar status item (NSStatusBar + NSImage template)
//! - Native file picker dialog (NSOpenPanel) for Bot avatars and composer attachments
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

}

#[cfg(not(target_os = "macos"))]
mod imp {
    use std::path::PathBuf;
    pub fn install_dock_and_tray_icons() {}
    pub fn pick_local_file(_images_only: bool, _multiple: bool) -> Vec<PathBuf> {
        vec![]
    }
    pub fn open_external_path(_path: &str) {}
}

pub use imp::{install_dock_and_tray_icons, open_external_path, pick_local_file};
