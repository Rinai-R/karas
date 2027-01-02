//! End-to-end tests: the real app in an offscreen window with real fonts and rendering, worked
//! with the mouse and the keyboard, against a [`FakeCore`] on a real socket.
//!
//! Each test runs in a process of its own with an empty home, so none sees the user's sessions
//! or another test's. Screenshots go to `target/e2e`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AppContext, Bounds, Context, HeadlessAppContext, Keystroke, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, ScrollDelta,
    ScrollEvent, TouchPhase, Window, WindowHandle, point, px, size,
};
use karas_core::herdr::live::Update;

use super::KarasApp;
use crate::ui::assets::{KarasAssets, bundled_fonts};
use crate::ui::mark::PLACES;
use core::FakeCore;

mod agent_messages;
mod archive;
mod blocks;
mod chat;
mod code_font;
mod column;
mod copying;
mod core;
mod core_host;
mod diff;
mod exits;
mod input_habits;
mod long_messages;
mod long_text;
mod main_triggers;
mod memory;
mod notices;
mod page_notes;
mod phone_notes;
mod phones;
mod picture_notes;
mod pictures;
mod queue;
mod reply_notes;
mod scopes;
mod search;
mod selection;
mod sends;
mod sent_notes;
mod sessions;
mod settings;
mod shown_pictures;
mod status;
mod steps;
mod telling;
mod terminal;
mod terminal_pictures;
mod terminal_quote;
mod terminal_size;
mod text_menu;
mod topics;
mod triggers;
mod typed_size;
mod viewer;
mod waiting;
mod window;
mod workspaces;

/// What a test's process is told by the environment.
const HOME_VAR: &str = "KARAS_E2E_HOME";
const LIMIT: Duration = Duration::from_secs(120);
const PATIENCE: Duration = Duration::from_secs(15);

const OMP: &str = r#"#!/bin/sh
echo '{"models":[
{"provider":"fake","kind":"chat","id":"large","selector":"fake/large","name":"Fake Large","contextWindow":200000,"reasoning":true,"thinking":["low","high"]},
{"provider":"fake","kind":"chat","id":"small","selector":"fake/small","name":"Fake Small","contextWindow":64000,"reasoning":true,"thinking":["low","high"]}
]}'
"#;

/// Notes what it was asked to open.
const OPEN: &str = "#!/bin/sh\necho \"$@\" >> \"$HOME/opened\"\n";

struct E2e {
    cx: HeadlessAppContext,
    window: WindowHandle<KarasApp>,
    core: FakeCore,
    home: PathBuf,
    mouse: Point<Pixels>,
    name: String,
}

/// Runs `scenario` once the sessions `before` sets up are there and the app has started.
fn e2e<B: Fn(&FakeCore), S: Fn(&mut E2e)>(before: B, scenario: S) {
    e2e_and_after(before, scenario, |_| {});
}

/// As [`e2e`]. `after` gets the home once the app has quit.
fn e2e_and_after<B: Fn(&FakeCore), S: Fn(&mut E2e)>(
    before: B,
    scenario: S,
    after: impl Fn(&std::path::Path),
) {
    in_own_process::<S>(true, |home, name| {
        let core = FakeCore::listen(&home.join("s"), &home);
        before(&core);
        let mut t = E2e::open(core, home, name);
        scenario(&mut t);
        t.shot("end");
        let home = t.home.clone();
        drop(t);
        after(&home);
    });
}

/// As [`e2e`], and runs `later` once the app has quit and started again.
fn e2e_and_again<B: Fn(&FakeCore), S: Fn(&mut E2e)>(
    before: B,
    scenario: S,
    later: impl Fn(&mut E2e),
) {
    in_own_process::<S>(true, |home, name| {
        let core = FakeCore::listen(&home.join("s"), &home);
        before(&core);
        let mut t = E2e::open(core.clone(), home.clone(), name);
        scenario(&mut t);
        // Unlike after a real restart the process is still there, and in it the queue that has the
        // lock and would go on sending. Without a core it takes no more, and what it took lands.
        let outbox = t.app(|app, _| app.outbox.clone());
        outbox.take(&Update::Lost);
        t.until("nothing to be on its way", |t| {
            let panes = t.app(|app, _| app.sessions.snapshot().panes.clone());
            panes.iter().all(|pane| !outbox.is_under_way(&pane.address))
        });
        drop(t);
        let _ = std::fs::remove_file(home.join("config/queue.lock"));
        let mut t = E2e::open(core, home, name);
        later(&mut t);
        t.shot("end");
    });
}

/// For what happens while Karas isn't open. `scenario` can open it with [`E2e::open`].
fn in_own_process_with_core<S: Fn(FakeCore, PathBuf, &str)>(scenario: S) {
    in_own_process::<S>(true, |home, name| {
        scenario(FakeCore::listen(&home.join("s"), &home), home.clone(), name);
    });
}

/// Runs `body` with the home and the name of the test `S` belongs to.
fn in_own_process<S>(core_given: bool, body: impl FnOnce(PathBuf, &str)) {
    // `Karas::app::e2e::chat::some_test::{{closure}}`
    let name = std::any::type_name::<S>();
    let name = name.split("::").skip(1).take_while(|part| !part.starts_with('{'));
    let name = name.collect::<Vec<_>>().join("::");
    match std::env::var_os(HOME_VAR) {
        None => run_apart(&name, core_given),
        Some(home) => {
            std::thread::spawn(|| {
                std::thread::sleep(LIMIT);
                eprintln!("the test hangs");
                std::process::exit(1);
            });
            body(PathBuf::from(home), &name);
        }
    }
}

fn run_apart(name: &str, core_given: bool) {
    use std::os::unix::fs::PermissionsExt;
    // Short: a socket's path has little room.
    let id = uuid::Uuid::new_v4().simple().to_string();
    let home = PathBuf::from(format!("/private/tmp/karas-{}", &id[..10]));
    for dir in ["bin", "tmp", "work"] {
        std::fs::create_dir_all(home.join(dir)).unwrap();
    }
    // Neither which other agents this machine has may matter, nor may a test open something.
    let nothing = "#!/bin/sh\n";
    for (name, script) in [("omp", OMP), ("claude", nothing), ("open", OPEN)] {
        let program = home.join("bin").join(name);
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut test = std::process::Command::new(std::env::current_exe().unwrap());
    test.args([name, "--exact", "--nocapture"])
        .env_clear()
        .env(HOME_VAR, &home)
        .env("HOME", &home)
        .env("TMPDIR", home.join("tmp"))
        .env("PATH", format!("{}:/usr/bin:/bin", home.join("bin").display()))
        .env("KARAS_CONFIG_HOME", home.join("config"))
        .env("KARAS_LANG", "en")
        .env("RUST_BACKTRACE", "1")
        // Neither this machine's herdr-core nor its real releases.
        .env("HERDR_CORE_DIRS", home.join("bin"))
        .env("KARAS_RELEASES_URL", format!("file://{}/karas-releases", home.display()))
        .env("HERDR_RELEASES_URL", format!("file://{}/releases", home.display()));
    if core_given {
        test.env("HC_TERMINAL_SOCKET", home.join("s"));
    }
    let out = test.output().unwrap();
    let _ = std::fs::remove_dir_all(&home);
    let (stdout, stderr) =
        (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{stdout}\n{stderr}");
    assert!(stdout.contains("1 passed"), "no test is called {name}");
}

impl E2e {
    fn open(core: FakeCore, home: PathBuf, name: &str) -> Self {
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(gpui_platform_apple::AppleTextSystem::new()),
            Arc::new(KarasAssets),
            gpui_platform::current_headless_renderer,
        );
        cx.allow_parking();
        cx.update(|cx| {
            cx.text_system().add_fonts(bundled_fonts()).unwrap();
            crate::ui::components::register_input_keybindings(cx);
            crate::command::bind_keys(cx);
            crate::platform::macos_chrome::ignore_toolbar_keys(cx);
        });
        let window = cx
            .open_window(size(px(1440.0), px(900.0)), |window, cx| {
                cx.new(|cx| KarasApp::new(window, cx))
            })
            .unwrap();
        let mut t =
            Self { cx, window, core, home, mouse: point(px(0.0), px(0.0)), name: name.to_string() };
        t.window(|window, _| window.activate_window());
        t.run(300);
        t
    }

    fn window<R>(&mut self, f: impl FnOnce(&mut Window, &mut gpui::App) -> R) -> R {
        self.cx.update_window(self.window.into(), |_, window, cx| f(window, cx)).unwrap()
    }

    /// Looks into the app, for what can't be seen on screen.
    fn app<R>(&mut self, f: impl FnOnce(&mut KarasApp, &mut Context<KarasApp>) -> R) -> R {
        self.window.update(&mut self.cx, |app, _, cx| f(app, cx)).unwrap()
    }

    fn frame(&mut self) {
        self.cx.run_until_parked();
        self.window(|window, cx| {
            window.simulate_next_frame(cx);
        });
        PLACES.with_borrow_mut(|places| places.clear());
        self.window(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    fn resize(&mut self, width: f32, height: f32) {
        self.window(|window, cx| {
            window.resize(size(px(width), px(height)));
            // The window of the tests doesn't tell of it.
            window.bounds_changed(cx);
        });
        self.run(600);
    }

    /// Lets the app run for this long, at some 60 frames per second.
    fn run(&mut self, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        let mut last = Instant::now();
        loop {
            self.frame();
            std::thread::sleep(Duration::from_millis(16).saturating_sub(last.elapsed()));
            let now = Instant::now();
            self.cx.advance_clock(now - last);
            last = now;
            if now >= end {
                return self.frame();
            }
        }
    }

    /// Waits for `done`, and fails with a screenshot if it doesn't come.
    #[track_caller]
    fn until(&mut self, what: &str, done: impl FnMut(&mut Self) -> bool) {
        self.until_within(PATIENCE, what, done);
    }

    /// As [`Self::until`], for what has a limit of its own.
    #[track_caller]
    fn until_within(&mut self, limit: Duration, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        let start = Instant::now();
        while !done(self) {
            if start.elapsed() > limit {
                let shot = self.shot("failed");
                let names = PLACES.with_borrow(|p| p.keys().cloned().collect::<Vec<_>>());
                panic!("no {what}, see {}\non screen: {names:?}\n{}", shot.display(), self.text());
            }
            self.run(30);
        }
    }

    /// Where the element with this id is, if any of it can be seen.
    fn find(&self, id: &str) -> Option<Bounds<Pixels>> {
        let seen = PLACES.with_borrow(|places| places.get(id).copied())?;
        (seen.size.width > px(1.0) && seen.size.height > px(1.0)).then_some(seen)
    }

    fn sees(&self, id: &str) -> bool {
        self.find(id).is_some()
    }

    /// The ids on screen that start with `prefix`.
    fn all(&self, prefix: &str) -> Vec<String> {
        PLACES.with_borrow(|places| {
            places.keys().filter(|id| id.starts_with(prefix)).cloned().collect()
        })
    }

    #[track_caller]
    fn bounds(&mut self, id: &str) -> Bounds<Pixels> {
        self.until(id, |t| t.sees(id));
        self.find(id).unwrap()
    }

    fn input(&mut self, event: PlatformInput) {
        self.window(|window, cx| {
            window.dispatch_event(event, cx);
        });
        self.frame();
    }

    fn move_to(&mut self, position: Point<Pixels>, pressed: Option<MouseButton>) {
        self.mouse = position;
        self.input(PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: pressed,
            modifiers: Modifiers::default(),
        }));
    }

    #[track_caller]
    fn hover(&mut self, id: &str) {
        let center = self.bounds(id).center();
        self.move_to(center, None);
        self.run(60);
    }

    fn press(&mut self, button: MouseButton, click_count: usize) {
        self.input(PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: self.mouse,
            modifiers: Modifiers::default(),
            click_count,
            first_mouse: false,
        }));
    }

    fn release(&mut self, button: MouseButton, click_count: usize) {
        self.input(PlatformInput::MouseUp(MouseUpEvent {
            button,
            position: self.mouse,
            modifiers: Modifiers::default(),
            click_count,
        }));
    }

    fn click_at(&mut self, position: Point<Pixels>) {
        self.move_to(position, None);
        self.press(MouseButton::Left, 1);
        self.release(MouseButton::Left, 1);
        self.run(60);
    }

    #[track_caller]
    fn click(&mut self, id: &str) {
        // What only shows under the mouse has to be there before the press.
        self.hover(id);
        let center = self.bounds(id).center();
        self.click_at(center);
    }

    fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        self.move_to(from, None);
        self.press(MouseButton::Left, 1);
        for step in 1..=8 {
            self.move_to(from + (to - from) * (step as f32 / 8.0), Some(MouseButton::Left));
        }
        self.release(MouseButton::Left, 1);
        self.run(60);
    }

    /// Turns the wheel under the mouse; positive goes up.
    fn wheel(&mut self, dy: f32) {
        self.input(PlatformInput::Scroll(ScrollEvent {
            position: self.mouse,
            delta: ScrollDelta::Pixels(point(px(0.0), px(dy))),
            modifiers: Modifiers::default(),
            touch_phase: TouchPhase::Moved,
            source: Default::default(),
        }));
        self.run(60);
    }

    /// Presses keys, such as `cmd-c`, one after another.
    fn keys(&mut self, keys: &'static str) {
        for key in keys.split(' ') {
            let key = Keystroke::parse(key).unwrap();
            self.window(|window, cx| window.dispatch_keystroke(key, cx));
            self.frame();
        }
        self.run(30);
    }

    fn type_text(&mut self, text: &str) {
        for ch in text.chars() {
            let key = Keystroke {
                modifiers: Modifiers::default(),
                key: if ch == ' ' { "space".to_string() } else { ch.to_lowercase().to_string() },
                key_char: Some(ch.to_string()),
                ..Default::default()
            };
            self.window(|window, cx| window.dispatch_keystroke(key, cx));
        }
        self.run(30);
    }

    /// The text of the open conversation as it was last drawn.
    fn text(&self) -> String {
        // Without a conversation nothing replaces what the last one drew.
        let open = |id: &str| PLACES.with_borrow(|places| places.contains_key(id));
        if !["composer-input", "topic-input", "ended-close"].iter().any(|id| open(id)) {
            return String::new();
        }
        let runs = crate::content::chat_selection::painted();
        runs.into_iter().map(|(text, _)| text).collect::<Vec<_>>().join("\n")
    }

    #[track_caller]
    fn until_text(&mut self, text: &str) {
        self.until(text, |t| t.text().contains(text));
    }

    /// Where the paragraph with this text is.
    #[track_caller]
    fn text_bounds(&mut self, text: &str) -> Bounds<Pixels> {
        self.until_text(text);
        let mut runs = crate::content::chat_selection::painted().into_iter();
        runs.find(|(run, _)| run.contains(text)).unwrap().1
    }

    /// What macOS was asked to open so far.
    fn opened(&self) -> Vec<String> {
        let opened = std::fs::read_to_string(self.home.join("opened")).unwrap_or_default();
        opened.lines().map(str::to_string).collect()
    }

    fn clipboard(&mut self) -> String {
        let item = self.window(|_, cx| cx.read_from_clipboard());
        item.and_then(|item| item.text()).unwrap_or_default()
    }

    fn picture(&mut self) -> image::RgbaImage {
        self.frame();
        self.cx.capture_screenshot(self.window.into()).unwrap()
    }

    /// The pixels of a part of the window.
    fn picture_of(&mut self, area: Bounds<Pixels>) -> image::RgbaImage {
        let full = self.picture();
        let wide = self.window(|window, _| window.viewport_size().width);
        let scale = full.width() as f32 / f32::from(wide);
        let at = |v: Pixels| (f32::from(v).max(0.0) * scale) as u32;
        let (x, y) = (at(area.origin.x), at(area.origin.y));
        image::imageops::crop_imm(&full, x, y, at(area.size.width), at(area.size.height)).to_image()
    }

    fn shot(&mut self, label: &str) -> PathBuf {
        let dir = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/e2e"));
        std::fs::create_dir_all(&dir).unwrap();
        let test = self.name.trim_start_matches("app::e2e::").replace("::", "-");
        let path = dir.join(format!("{test}-{label}.png"));
        self.picture().save(&path).unwrap();
        path
    }

    /// The sidebar row of a session, in whichever group it is.
    fn row(&self, address: &str) -> Option<String> {
        let ids = ["pane", "need", "work"].map(|group| format!("sb-{group}-hc:{address}"));
        ids.into_iter().find(|id| self.sees(id))
    }

    /// Opens a session from the sidebar.
    #[track_caller]
    fn open_session(&mut self, address: &str) {
        self.until("its row", |t| t.row(address).is_some());
        let row = self.row(address).unwrap();
        self.click(&row);
        self.until("the session", |t| t.is_open(address));
    }

    fn is_open(&mut self, address: &str) -> bool {
        let id = format!("hc:{address}");
        self.app(|app, _| app.active_pane_id.as_ref() == Some(&id))
    }

    /// How far the end of the conversation is below what shows.
    fn below(&mut self) -> f32 {
        self.app(|app, _| {
            let scroll = &app.chat_scroll_handle;
            f32::from(scroll.max_offset().y + scroll.offset().y)
        })
    }

    /// Writes a message and sends it.
    #[track_caller]
    fn send(&mut self, text: &str) {
        self.click("composer-input");
        self.type_text(text);
        self.keys("enter");
    }
}

/// How many pixels of the two pictures clearly differ.
fn difference(a: &image::RgbaImage, b: &image::RgbaImage) -> usize {
    assert_eq!(a.dimensions(), b.dimensions());
    let far = |(a, b): (&image::Rgba<u8>, &image::Rgba<u8>)| {
        a.0.iter().zip(b.0).any(|(a, b)| a.abs_diff(b) > 24)
    };
    a.pixels().zip(b.pixels()).filter(|&pair| far(pair)).count()
}

/// Fails unless the two pictures look the same, saying where they don't.
#[track_caller]
fn assert_same(a: &image::RgbaImage, b: &image::RgbaImage, what: &str) {
    let count = difference(a, b);
    let mut area = (u32::MAX, u32::MAX, 0, 0);
    for ((x, y, p), q) in a.enumerate_pixels().zip(b.pixels()) {
        if p.0.iter().zip(q.0).any(|(p, q)| p.abs_diff(q) > 24) {
            area = (area.0.min(x), area.1.min(y), area.2.max(x), area.3.max(y));
        }
    }
    assert!(count == 0, "{what}: {count} pixels differ within {area:?}");
}

/// How many clearly different colours there are.
fn colours(picture: &image::RgbaImage) -> usize {
    let coarse = picture.pixels().map(|p| [p[0] >> 4, p[1] >> 4, p[2] >> 4]);
    coarse.collect::<std::collections::HashSet<_>>().len()
}
