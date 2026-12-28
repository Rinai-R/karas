//! herdr-core missing or down when the app opens. What stands in for its program leaves a mark
//! when it is told to start, and only then does a fake core answer where the real one would.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use super::*;

const HC: &str = r#"#!/bin/sh
case "$1 $2" in
"--version ") echo "hc 0.1.23" ;;
"server start") [ -e "$HOME/broken" ] && { echo "no room" >&2; exit 1; }; echo x >> "$HOME/started" ;;
*) exit 1 ;;
esac
"#;

fn without_core<B: Fn(&Path), S: Fn(&mut E2e)>(before: B, scenario: S) {
    in_own_process::<S>(false, |home, name| {
        before(&home);
        let at = home.clone();
        std::thread::spawn(move || {
            while !at.join("started").exists() {
                std::thread::sleep(Duration::from_millis(20));
            }
            let dir = at.join(".local/state/herdr-core/default");
            std::fs::create_dir_all(&dir).unwrap();
            let core = FakeCore::listen(&dir.join("default.sock"), &at);
            let session = core.add_session("omp", "work");
            core.reply(&session, "Back again.");
        });
        let unused = FakeCore::listen(&home.join("s"), &home);
        let mut t = E2e::open(unused, home, name);
        scenario(&mut t);
        t.shot("end");
    });
}

fn put_program(file: &Path, text: &str) {
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
    std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn a_core_that_is_down_is_started_when_the_app_opens() {
    without_core(
        |home| put_program(&home.join("bin/herdr-core"), HC),
        |t| {
            t.until_text("Back again.");
            t.until("the notice to go", |t| !t.sees("sb-core"));
            assert_eq!(std::fs::read_to_string(t.home.join("started")).unwrap(), "x\n");
        },
    );
}

#[test]
fn a_core_that_cannot_start_says_why_and_can_be_tried_again() {
    without_core(
        |home| {
            put_program(&home.join("bin/herdr-core"), HC);
            std::fs::write(home.join("broken"), "").unwrap();
        },
        |t| {
            t.bounds("welcome-btn");
            t.run(1500);
            t.shot("failed-to-start");
            let why = t.app(|app, _| app.core_notice().map(|notice| notice.detail));
            assert_eq!(why.as_deref(), Some("no room"));
            std::fs::remove_file(t.home.join("broken")).unwrap();
            t.click("sb-core-action");
            t.until_text("Back again.");
        },
    );
}

#[test]
fn a_missing_core_is_installed_only_when_asked() {
    without_core(
        |home| {
            put_program(&home.join("releases/herdr-core"), HC);
            let install = "cp \"$HOME/releases/herdr-core\" \"$HOME/bin/herdr-core\"\n";
            put_program(&home.join("releases/core/install.sh"), install);
        },
        |t| {
            t.bounds("welcome-btn");
            t.run(2500);
            t.shot("missing");
            assert!(!t.home.join("bin/herdr-core").exists());
            t.click("welcome-btn");
            t.until_text("Back again.");
        },
    );
}
