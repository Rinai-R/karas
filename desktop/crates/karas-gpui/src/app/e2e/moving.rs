//! Karas on a disk image, where nothing can take its place.

use std::process::{Command, Stdio};

use karas_core::system::updates::Installed;

use super::scopes::looks;
use super::settings::{app, does, one_session, open};
use super::*;

const ASKED: &str = "Move Karas to Applications";
const FIRST: &str = "Move it to Applications first";

/// A mounted disk image with Karas on it.
struct Disk(PathBuf);

impl Disk {
    fn mount(t: &E2e) -> Self {
        let (image, at) = (t.home.join("karas.dmg"), t.home.join("disk"));
        if !image.exists() {
            let app = app(&t.home.join("made"), "0.3.4");
            // As on what a browser has downloaded.
            does("/usr/bin/xattr", &["-w", "com.apple.quarantine", "0081;00000000;Safari;", &path(&app)]);
            let made = path(&t.home.join("made"));
            does("/usr/bin/hdiutil", &["create", "-quiet", "-srcfolder", &made, &path(&image)]);
        }
        let args = ["attach", "-quiet", "-nobrowse", "-readonly", "-mountpoint", &path(&at), &path(&image)];
        does("/usr/bin/hdiutil", &args);
        Self(at)
    }

    fn app(&self) -> Option<Installed> {
        Some(Installed::new(self.0.join("Karas.app"), "identifier \"karas\"".to_string()))
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        let _ = Command::new("/usr/bin/hdiutil").args(["detach", "-quiet", "-force"]).arg(&self.0).status();
    }
}

fn path(path: &std::path::Path) -> String {
    path.to_string_lossy().into_owned()
}

/// What a start from the disk does.
fn start_from(t: &mut E2e, disk: &Disk) {
    let this = disk.app();
    t.app(|app, cx| app.look_if_stuck(move || this, cx));
}

fn said(t: &mut E2e) -> String {
    t.app(|app, _| app.said()).unwrap_or_default()
}

#[track_caller]
fn until_said(t: &mut E2e, text: &str) {
    t.until(text, |t| said(t) == text);
}

fn about(t: &mut E2e) -> String {
    t.app(|app, _| app.update.text(app.lang)).unwrap_or_default()
}

fn version_there(t: &E2e) -> String {
    let plist = t.home.join("Applications/Karas.app/Contents/Info.plist");
    let plist = std::fs::read_to_string(plist).unwrap_or_default();
    let version = plist.split("CFBundleShortVersionString</key><string>").nth(1);
    version.and_then(|rest| rest.split('<').next()).unwrap_or_default().to_string()
}

fn in_applications(t: &E2e) -> usize {
    std::fs::read_dir(t.home.join("Applications")).unwrap().count()
}

/// Whether Karas was told to start again.
fn restarts(t: &mut E2e) -> std::rc::Rc<std::cell::Cell<bool>> {
    let is_told = std::rc::Rc::new(std::cell::Cell::new(false));
    let told = is_told.clone();
    t.window(|_, cx| cx.on_app_restart(move |_| told.set(true)).detach());
    is_told
}

#[test]
fn karas_on_a_disk_image_moves_to_applications_and_goes_on_from_there() {
    e2e(one_session, |t| {
        std::fs::create_dir(t.home.join("Applications")).unwrap();
        let disk = Disk::mount(t);
        let marked = Command::new("/usr/bin/xattr").arg(disk.0.join("Karas.app")).output().unwrap();
        assert!(String::from_utf8_lossy(&marked.stdout).contains("com.apple.quarantine"));
        let is_restarted = restarts(t);
        start_from(t, &disk);
        until_said(t, ASKED);
        t.run(400);
        t.shot("asked");
        t.click("notice-action");
        t.until("the restart", |_| is_restarted.get());

        let there = t.home.join("Applications/Karas.app");
        does("/usr/bin/codesign", &["--verify", "--strict", &path(&there)]);
        assert_eq!((version_there(t).as_str(), in_applications(t)), ("0.3.4", 1));
        // macOS would run one that is marked from a read-only place again.
        let marked = Command::new("/usr/bin/xattr").arg("-r").arg(&there).output().unwrap();
        assert!(!String::from_utf8_lossy(&marked.stdout).contains("com.apple.quarantine"));
    });
}

#[test]
fn another_karas_in_applications_is_only_replaced_if_told_to_and_not_while_it_is_open() {
    e2e(one_session, |t| {
        let there = app(&t.home.join("Applications"), "0.3.2");
        let disk = Disk::mount(t);
        let is_restarted = restarts(t);
        start_from(t, &disk);
        until_said(t, ASKED);
        t.click("notice-action");
        until_said(t, "Karas 0.3.2 is in Applications already");
        t.run(400);
        t.shot("taken");
        // The second half of a double click doesn't answer that.
        t.press(MouseButton::Left, 2);
        t.release(MouseButton::Left, 2);
        t.run(300);
        assert_eq!(said(t), "Karas 0.3.2 is in Applications already");
        assert_eq!(version_there(t), "0.3.2");

        let mut open = Command::new("/bin/bash")
            .args(["-c", "exec -a \"$0\" cat"])
            .arg(there.join("Contents/MacOS/Karas"))
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        t.click("notice-action");
        t.until("the failure", |t| t.sees("notice-error"));
        t.run(400);
        t.shot("open");
        open.kill().unwrap();
        open.wait().unwrap();
        assert_eq!(said(t), "Karas wasn't moved: the one in Applications is open, quit it first");
        assert_eq!((version_there(t).as_str(), in_applications(t)), ("0.3.2", 1));

        t.click("notice-close");
        until_said(t, ASKED);
        t.click("notice-action");
        until_said(t, "Karas 0.3.2 is in Applications already");
        assert!(!is_restarted.get());
        t.click("notice-action");
        t.until("the restart", |_| is_restarted.get());
        assert_eq!((version_there(t).as_str(), in_applications(t)), ("0.3.4", 1));
    });
}

#[test]
fn who_may_not_move_karas_hears_why_and_a_closed_notice_stays_away_for_that_version() {
    use std::os::unix::fs::PermissionsExt;
    const WHY: &str = "Move Karas to Applications. Only an administrator of this Mac can do that";
    let scenario = |t: &mut E2e| {
        let applications = t.home.join("Applications");
        std::fs::create_dir(&applications).unwrap();
        std::fs::set_permissions(&applications, std::fs::Permissions::from_mode(0o555)).unwrap();
        let disk = Disk::mount(t);
        start_from(t, &disk);
        until_said(t, WHY);
        t.run(400);
        t.shot("barred");
        assert!(!t.sees("notice-action"));
        t.click("notice-close");
        until_said(t, "");
    };
    e2e_and_again(one_session, scenario, |t| {
        let disk = Disk::mount(t);
        start_from(t, &disk);
        t.until("it to be known", |t| about(t) == FIRST);
        t.run(600);
        assert_eq!(said(t), "");

        // Who looks for updates hears of it all the same, and not of a file system.
        t.app(|app, _| app.update = crate::app::updates::Update::Latest);
        let this = disk.app();
        t.app(|app, cx| app.look_for_update_of(move || this, true, cx));
        t.until("it to be said", |t| about(t) == FIRST);
        open(t, "set-nav-about");
        t.bounds("set-update-why");
        t.shot("about");
        assert_eq!(said(t), "");
        t.keys("escape");

        // Another version says it again.
        std::fs::write(t.home.join("config/move-closed.json"), "\"0.0.1\"").unwrap();
        start_from(t, &disk);
        until_said(t, WHY);
    });
}

#[test]
fn pictures_of_the_move() {
    e2e(one_session, |t| {
        app(&t.home.join("Applications"), "0.3.2");
        let disk = Disk::mount(t);
        start_from(t, &disk);
        looks(t, |t, look| {
            t.bounds("notice-action");
            t.shot(&format!("asked-{look}"));
            t.click("notice-action");
            t.until("the question", |t| said(t).contains("0.3.2"));
            t.run(400);
            t.shot(&format!("taken-{look}"));
            start_from(t, &disk);
            t.until("the first question", |t| !said(t).contains("0.3.2"));
            open(t, "set-nav-about");
            t.shot(&format!("about-{look}"));
            t.keys("escape");
            t.run(400);
        });
    });
}
