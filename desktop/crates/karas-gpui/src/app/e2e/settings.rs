use super::*;

pub(super) fn one_session(core: &FakeCore) {
    let address = core.add_session("omp", "work");
    let thinking = serde_json::json!([
        { "type": "thinking", "thinking": "a-secret-thought" },
        { "type": "text", "text": "Done." }
    ]);
    core.record(&address, serde_json::json!({ "role": "assistant", "content": thinking }));
    core.set(&address, "status", serde_json::json!({ "state": "done" }));
}

fn saved(t: &E2e) -> String {
    std::fs::read_to_string(t.home.join("config/settings.jsonc")).unwrap_or_default()
}

pub(super) fn open(t: &mut E2e, page: &str) {
    t.keys("cmd-,");
    t.bounds("settings-modal-card");
    t.click(page);
    t.bounds("settings-back-btn");
    t.run(400);
}

#[test]
fn plus_and_minus_change_the_size_of_the_conversation() {
    e2e(one_session, |t| {
        t.until_text("Done.");
        // As usual, the composer has the focus.
        t.click("composer-input");
        t.run(300);
        let usual = t.picture();
        let size = |t: &mut E2e| t.app(|app, _| app.cfg.chat.font_size);
        t.keys("cmd-= cmd-= cmd-+");
        t.run(300);
        assert_eq!(size(t), 16);
        t.until("the size to be saved", |t| saved(t).contains("\"fontSize\": 16"));
        assert!(difference(&usual, &t.picture()) > 200, "the text looks the same");
        t.shot("larger");
        t.keys("cmd-0");
        assert_eq!(size(t), 13);
        t.keys("cmd--");
        assert_eq!(size(t), 12);
        assert!(t.app(|app, cx| app.composer_input.read(cx).text().is_empty()));
    });
}

#[test]
fn enter_in_the_command_palette_does_what_a_click_does() {
    e2e(one_session, |t| {
        let pick = |t: &mut E2e, name: &str| {
            t.keys("cmd-shift-p");
            t.run(300);
            t.type_text(name);
            t.shot(&format!("palette-{}", name.replace(' ', "-")));
            t.keys("enter");
            t.until("the palette to go", |t| {
                t.app(|app, _| app.active_modal == crate::app::ActiveModal::None)
            });
            t.run(300);
        };
        pick(t, "paper");
        t.until("the theme to be saved", |t| saved(t).contains("\"paper\""));
        assert!(t.app(|app, _| !app.theme.dark && app.cfg_raw.contains("\"paper\"")));

        pick(t, "find in");
        t.type_text("done");
        let (find, composer) = t.app(|app, cx| {
            let text = |i: &gpui::Entity<_>| -> String {
                let input: &crate::ui::components::KarasTextInput = i.read(cx);
                input.text().to_string()
            };
            (text(&app.chat_find_input), text(&app.composer_input))
        });
        assert_eq!((find.as_str(), composer.as_str()), ("done", ""));
        t.keys("escape");

        // The same command from the composer and from the keyboard.
        t.click("composer-input");
        t.type_text("/settings");
        t.keys("enter");
        t.bounds("settings-modal-card");
        t.keys("cmd-,");
        t.until("the settings to go", |t| !t.sees("settings-modal-card"));
        t.keys("cmd-/");
        t.bounds("settings-modal-card");
        t.run(400);
        t.shot("shortcuts");
    });
}

#[test]
fn choosing_chinese_changes_the_window_at_once_and_stays() {
    e2e(one_session, |t| {
        t.run(300);
        let sidebar = Bounds::new(point(px(16.0), px(50.0)), size(px(100.0), px(190.0)));
        let english = t.picture_of(sidebar);
        t.click("sb-settings-btn");
        t.click("set-lang-1");
        t.until("the choice to be saved", |t| saved(t).contains("\"zh\""));
        t.click("settings-close-btn");
        t.until("the settings to go", |t| !t.sees("settings-modal-backdrop"));
        t.run(300);
        assert!(difference(&english, &t.picture_of(sidebar)) > 200);
        assert_eq!(t.app(|app, _| app.lang), karas_core::system::i18n::Lang::Zh);
    });
}

#[test]
fn pages_go_back_to_where_they_were_opened_from() {
    e2e(one_session, |t| {
        t.keys("cmd-,");
        for page in ["theme", "layout", "chat", "dictation", "shortcuts", "config", "about"] {
            t.click(&format!("set-nav-{page}"));
            t.bounds("settings-back-btn");
            t.run(350);
            t.shot(page);
            t.click("settings-back-btn");
            t.until("the first page", |t| t.sees("set-nav-theme"));
            t.run(350);
        }
        // Where the settings are, nothing behind them reacts.
        t.keys("escape");
        t.until("the settings to go", |t| !t.sees("settings-modal-backdrop"));
    });
}

#[test]
fn thoughts_fold_when_asked_to() {
    e2e(one_session, |t| {
        t.until_text("a-secret-thought");
        open(t, "set-nav-chat");
        t.click("set-exp-think");
        t.until("the choice to be saved", |t| saved(t).contains("\"thinking\": false"));
        t.keys("escape");
        t.until("the thought to fold", |t| !t.text().contains("a-secret-thought"));
    });
}

#[test]
fn material_font_and_theme_can_be_chosen() {
    e2e(one_session, |t| {
        open(t, "set-nav-layout");
        t.click("set-mat-3");
        t.until("glass", |t| saved(t).contains("\"glass\""));
        t.click("settings-back-btn");
        t.run(400);
        t.click("set-nav-chat");
        t.click("set-nav-font-chat");
        t.until("the fonts", |t| t.all("set-font-").len() > 5);
        t.run(400);
        let font = t.all("set-font-").remove(3);
        t.click(&font);
        t.until("the font to be saved", |t| !t.app(|app, _| app.cfg.chat.font.clone()).is_empty());
        t.click("settings-back-btn");
        t.run(400);
        t.click("settings-back-btn");
        t.run(400);
        t.click("set-nav-theme");
        t.click("set-theme-paper");
        t.until("the light theme", |t| t.app(|app, _| !app.theme.dark));
        t.keys("escape");
        t.until_text("Done.");
    });
}

#[test]
fn edits_of_the_file_apply_and_a_broken_file_is_told() {
    e2e(one_session, |t| {
        let file = t.home.join("config/settings.jsonc");
        std::fs::create_dir_all(t.home.join("config")).unwrap();
        std::fs::write(&file, "{ \"chat\": { \"fontSize\": 21 } } // mine").unwrap();
        t.until("the new size", |t| t.app(|app, _| app.cfg.chat.font_size) == 21);
        std::fs::write(&file, "{ \"chat\": ").unwrap();
        t.bounds("ext-cfg-error-banner");
        assert_eq!(t.app(|app, _| app.cfg.chat.font_size), 21);
        std::fs::write(&file, "{}").unwrap();
        t.until("the warning to go", |t| !t.sees("ext-cfg-error-banner"));
    });
}

#[test]
fn a_skill_that_is_off_is_kept_from_new_sessions() {
    e2e(one_session, |t| {
        let told = |t: &mut E2e| {
            let before = t.core.calls("terminal.run").len();
            t.keys("cmd-n");
            t.bounds("new-chat-card");
            t.keys("enter");
            t.until("the new session", |t| t.core.calls("terminal.run").len() > before);
            t.until("the picker to go", |t| !t.sees("new-chat-card"));
            core::note_of(&t.core.calls("terminal.run").pop().unwrap())
        };
        let all = told(t);
        assert!(all.contains("- openui:") && all.contains("- diagrams:"), "{all}");

        open(t, "set-nav-skills");
        t.shot("skills");
        t.click("set-skill-openui");
        t.until("the choice to be saved", |t| saved(t).contains("\"openui\": false"));
        t.keys("escape");
        t.until("the settings to go", |t| !t.sees("settings-modal-backdrop"));
        let fewer = told(t);
        assert!(!fewer.contains("- openui:") && fewer.contains("- diagrams:"), "{fewer}");
    });
}

#[test]
fn a_newer_karas_is_told_of_where_it_cannot_be_installed() {
    e2e(one_session, |t| {
        let folder = t.home.join("karas-releases");
        let release = |version: &str| {
            let zip = |arch: &str| {
                let name = format!("Karas-macOS-{arch}.zip");
                serde_json::json!({ "name": name, "browser_download_url": "https://zip" })
            };
            let assets = [zip("arm64"), zip("x86_64")];
            serde_json::json!({ "tag_name": version, "html_url": "https://page", "assets": assets })
        };
        let text = |t: &mut E2e| t.app(|app, _| app.update.text(app.lang).unwrap_or_default());
        open(t, "set-nav-about");
        t.click("set-update");
        t.until("the failure", |t| text(t) == "The update failed");
        t.run(300);
        t.shot("failed");

        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("latest"), release("v0.0.1").to_string()).unwrap();
        t.click("set-update");
        t.until("nothing newer", |t| text(t) == "Up to date");
        assert!(!t.sees("sb-update"));

        std::fs::write(folder.join("latest"), release("v99.0.0").to_string()).unwrap();
        t.click("set-update");
        t.until("the newer one", |t| text(t) == "Karas 99.0.0 is out");
        t.run(300);
        t.shot("about");
        t.keys("escape");
        t.bounds("sb-update-action");
    });
}

pub(super) fn does(program: &str, args: &[&str]) {
    assert!(std::process::Command::new(program).args(args).status().unwrap().success(), "{program}");
}

/// An app in `folder` that says it is Karas, signed without a certificate.
pub(super) fn app(folder: &std::path::Path, version: &str) -> PathBuf {
    let app = folder.join("Karas.app");
    std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    std::fs::copy("/usr/bin/true", app.join("Contents/MacOS/Karas")).unwrap();
    let plist = format!(
        "<plist version=\"1.0\"><dict><key>CFBundleExecutable</key><string>Karas</string>\
         <key>CFBundleIdentifier</key><string>karas</string>\
         <key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"
    );
    std::fs::write(app.join("Contents/Info.plist"), plist).unwrap();
    does("/usr/bin/codesign", &["-f", "-s", "-", &app.to_string_lossy()]);
    app
}

/// The files of a running app may not be touched: without them macOS opens no file dialog for it.
#[test]
fn a_newer_karas_takes_the_place_of_the_app_only_when_that_quits() {
    use std::os::unix::fs::MetadataExt;

    use karas_core::system::updates::Installed;

    fn plist(home: &std::path::Path) -> String {
        std::fs::read_to_string(home.join("Applications/Karas.app/Contents/Info.plist")).unwrap()
    }

    let scenario = |t: &mut E2e| {
        let installed = app(&t.home.join("Applications"), "0.3.0");
        let program = installed.join("Contents/MacOS/Karas");
        let before = std::fs::metadata(&program).unwrap().ino();

        let folder = t.home.join("karas-releases");
        let new = app(&folder, "99.0.0");
        let zip = folder.join("new.zip");
        does("/usr/bin/ditto", &["-c", "-k", "--keepParent", &new.to_string_lossy(), &zip.to_string_lossy()]);
        let assets = ["arm64", "x86_64"].map(|arch| serde_json::json!({
            "name": format!("Karas-macOS-{arch}.zip"),
            "browser_download_url": format!("file://{}", zip.display()),
        }));
        let release =
            serde_json::json!({ "tag_name": "v99.0.0", "html_url": "https://page", "assets": assets });
        std::fs::write(folder.join("latest"), release.to_string()).unwrap();

        let this = Installed::new(installed, "identifier \"karas\"".to_string());
        t.app(|app, cx| app.look_for_update_of(move || Some(this), true, cx));
        t.until("the new one", |t| {
            t.app(|app, _| app.update.text(app.lang)).as_deref() == Some("Karas 99.0.0 is ready")
        });
        t.bounds("sb-update-action");
        assert!(plist(&t.home).contains("0.3.0"), "the app was replaced while it runs");
        assert_eq!(std::fs::metadata(&program).unwrap().ino(), before);
    };
    e2e_and_after(one_session, scenario, |home| {
        assert!(plist(home).contains("99.0.0"), "the new one isn't in place");
        let left = std::fs::read_dir(home.join("Applications")).unwrap().count();
        assert_eq!(left, 1, "only the app itself stays");
    });
}

#[test]
fn the_conversation_gets_an_opacity_of_its_own() {
    e2e(one_session, |t| {
        let file = t.home.join("config/settings.jsonc");
        let frosted = r#"{ "window": { "material": "frosted", "opacity": 0.6 } }"#;
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, frosted).unwrap();
        t.until("the frosted window", |t| t.app(|app, _| app.cfg.window.material == "frosted"));
        open(t, "set-nav-layout");
        t.shot("opacity");
        t.click("set-main-op-inc");
        t.until("the choice to be saved", |t| saved(t).contains("mainOpacity"));
        let window = t.app(|app, _| app.cfg.window.clone());
        assert_eq!((window.opacity, window.main_opacity), (0.6, Some(0.85)));
    });
}

#[test]
fn a_conversation_as_see_through_as_the_sidebar_keeps_its_own_color() {
    e2e(one_session, |t| {
        let file = t.home.join("config/settings.jsonc");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let mut colors = |opacity: f32| {
            let window = format!(
                r##"{{ "material": "frosted", "opacity": {opacity}, "mainOpacity": {opacity}, "sidebarColor": "#000000", "mainColor": "#16213d" }}"##
            );
            std::fs::write(&file, format!("{{ \"window\": {window} }}")).unwrap();
            t.until("the opacity", |t| t.app(|app, _| app.cfg.window.opacity == opacity as f64));
            t.move_to(point(px(700.0), px(5.0)), None);
            t.run(400);
            t.shot(&format!("see-through-{}", (opacity * 100.0) as u32));
            let picture = t.picture();
            let scale = picture.width() as f32 / 1440.0;
            let at = |x: f32, y: f32| picture.get_pixel((x * scale) as u32, (y * scale) as u32).0;
            // Within the sidebar, in the gap above the conversation, and within that.
            [at(100.0, 700.0), at(800.0, 3.0), at(800.0, 400.0)]
        };
        let [sidebar, gap, main] = colors(1.0);
        assert!(sidebar == gap && main[2] > sidebar[2] + 50, "{sidebar:?} {gap:?} {main:?}");
        let [sidebar, gap, main] = colors(0.5);
        assert!(sidebar == gap && main[2] > sidebar[2] + 20, "{sidebar:?} {gap:?} {main:?}");
    });
}

#[test]
fn the_sidebar_and_the_conversation_each_get_a_color() {
    e2e(one_session, |t| {
        let colors = |t: &mut E2e| {
            t.move_to(point(px(700.0), px(5.0)), None);
            t.run(400);
            let picture = t.picture();
            let scale = picture.width() as f32 / 1440.0;
            let at = |x: f32, y: f32| picture.get_pixel((x * scale) as u32, (y * scale) as u32).0;
            (at(100.0, 700.0), at(800.0, 400.0))
        };
        let near = |a: [u8; 4], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2);
        t.until_text("Done.");
        let plain = colors(t);

        open(t, "set-nav-layout");
        t.click("set-side-color-2");
        t.until("the sidebar's color", |t| saved(t).contains("sidebarColor"));
        t.shot("colors-page");
        t.keys("escape");
        let (sidebar, main) = colors(t);
        assert!(near(sidebar, [0x16, 0x21, 0x3d]) && main == plain.1, "{sidebar:?} {main:?}");

        open(t, "set-nav-layout");
        t.click("set-main-color-3");
        t.until("the conversation's color", |t| saved(t).contains("mainColor"));
        t.keys("escape");
        let (sidebar, main) = colors(t);
        assert!(near(sidebar, [0x16, 0x21, 0x3d]) && near(main, [0x23, 0x1a, 0x40]), "{main:?}");
        t.shot("colors-both");

        open(t, "set-nav-layout");
        t.click("set-side-color-0");
        t.click("set-main-color-0");
        t.until("the theme's colors", |t| !saved(t).contains("Color"));
        t.keys("escape");
        assert_eq!(colors(t), plain);

        // A color of one's own, in a light window.
        let file = t.home.join("config/settings.jsonc");
        let own = r##"{ "appearance": "light", "window": { "sidebarColor": "#ffd7a8", "mainColor": "#16213d" } }"##;
        std::fs::write(&file, own).unwrap();
        t.until("the light window", |t| t.app(|app, _| !app.theme.dark));
        t.shot("colors-light");
        open(t, "set-nav-layout");
        t.shot("colors-light-page");
    });
}

/// A landscape with a sun, whose shape shows whether it was stretched.
fn landscape(width: u32, height: u32) -> image::RgbaImage {
    let (w, h) = (width as f32, height as f32);
    let sun = (w * 0.72, h * 0.3, w.min(h) * 0.16);
    image::RgbaImage::from_fn(width, height, |x, y| {
        let (x, y) = (x as f32, y as f32);
        let hill = h * (0.68 + 0.08 * (x / w * 9.0).sin());
        let [r, g, b] = if (x - sun.0).hypot(y - sun.1) < sun.2 {
            [255.0, 214.0, 120.0]
        } else if y > hill {
            [30.0, 90.0 + 60.0 * (y - hill) / h, 80.0]
        } else {
            [70.0 + 150.0 * y / h, 90.0 + 40.0 * y / h, 190.0 - 40.0 * y / h]
        };
        image::Rgba([r as u8, g as u8, b as u8, 255])
    })
}

fn set_background(t: &mut E2e, name: &str, window: serde_json::Value) {
    let mut window = window;
    window["image"]["path"] = t.home.join(name).to_string_lossy().into();
    let appearance = window["appearance"].take();
    window.as_object_mut().unwrap().remove("appearance");
    let text = serde_json::json!({
        "appearance": appearance.as_str().unwrap_or("dark"),
        "language": "zh",
        "window": window,
    });
    std::fs::write(t.home.join("config/settings.jsonc"), text.to_string()).unwrap();
    t.until("the picture", |t| {
        t.app(|app, _| {
            let image = app.cfg.window.image.as_ref();
            image.is_some_and(|image| image.path.ends_with(name))
                && (app.background.picture.is_some() || app.background.missing)
        })
    });
    t.run(300);
}

#[test]
fn a_background_image_lies_behind_the_whole_window_once() {
    e2e(one_session, |t| {
        landscape(1600, 1000).save(t.home.join("wide.png")).unwrap();
        landscape(700, 1400).save(t.home.join("tall.png")).unwrap();
        landscape(180, 120).save(t.home.join("small.png")).unwrap();
        image::RgbaImage::from_pixel(1200, 800, image::Rgba([255; 4])).save(t.home.join("white.png")).unwrap();
        let mut cutout = landscape(500, 500);
        for (x, y, p) in cutout.enumerate_pixels_mut() {
            if (x as f32 - 250.0).hypot(y as f32 - 250.0) > 230.0 {
                p.0[3] = 0;
            }
        }
        cutout.save(t.home.join("cutout.png")).unwrap();
        t.until_text("Done.");
        let plain = t.picture();
        let fit = |t: &mut E2e| t.app(|app, _| app.background.picture.as_ref().map(|p| p.fit));
        use crate::ui::background::Fit;
        for (name, usual) in [
            ("wide.png", Fit::Cover),
            ("tall.png", Fit::Contain),
            ("small.png", Fit::Tile),
            ("cutout.png", Fit::Corner),
        ] {
            set_background(t, name, serde_json::json!({ "image": {}, "opacity": 0.6 }));
            assert_eq!(fit(t), Some(usual), "{name}");
            assert!(difference(&plain, &t.picture()) > 20_000, "{name} can't be seen");
            t.shot(name.trim_end_matches(".png"));
        }
        for (fit, appearance) in [("mirror", "dark"), ("cover", "light")] {
            let window = serde_json::json!({ "image": { "fit": fit }, "appearance": appearance });
            set_background(t, if fit == "mirror" { "small.png" } else { "wide.png" }, window);
            t.shot(&format!("{fit}-{appearance}"));
        }
        set_background(t, "white.png", serde_json::json!({ "image": {} }));
        t.shot("white");
        // A picture that is gone leaves the window as it was, and the settings say so.
        set_background(t, "none.png", serde_json::json!({ "image": {} }));
        assert!(t.app(|app, _| app.background.missing && app.background.picture.is_none()));
    });
}

#[test]
fn the_part_of_the_background_that_shows_is_picked_with_the_mouse() {
    e2e(one_session, |t| {
        landscape(900, 1000).save(t.home.join("wide.png")).unwrap();
        t.until_text("Done.");
        open(t, "set-nav-layout");
        t.click("set-nav-background");
        t.bounds("set-bg-pick");
        t.run(400);
        t.shot("none");
        t.keys("escape");
        set_background(t, "wide.png", serde_json::json!({ "image": { "fit": "cover" } }));
        open(t, "set-nav-layout");
        t.click("set-nav-background");
        t.run(400);
        let preview = t.bounds("set-bg-preview");
        t.drag(preview.center(), preview.center() + point(px(0.0), px(60.0)));
        let y = t.app(|app, _| app.cfg.window.image.as_ref().unwrap().y).unwrap();
        assert!(y < 0.45, "{y}");
        t.until("the place to be saved", |t| saved(t).contains(&format!("\"y\": {y}")));
        t.shot("picked");
        t.click("set-bg-fit-3");
        t.until("the corner", |t| saved(t).contains("\"corner\""));
        t.run(300);
        t.shot("corner");
        t.click("set-bg-light");
        t.until("one for light windows", |t| saved(t).contains("\"lightImage\""));
        t.click("set-bg-remove");
        t.until("it to be gone", |t| !saved(t).contains("mage\": {"));
        assert!(t.app(|app, _| app.background.picture.is_none()));
    });
}
