mod app;
mod assets;
mod backdrop;
mod browser;
mod chat_selection;
mod chat_view;
mod column;
mod command;
mod components;
mod composer_extras;
mod dialog;
mod dictation;
mod files_panel;
mod glide;
mod image_cache;
mod macos_chrome;
mod mark;
mod markdown;
mod mascot;
mod motion;
mod openui_view;
mod rich_media;
mod settings_modal;
mod side_chat;
mod sidebar;
mod steps;
mod terminal_view;
mod theme;
mod topic_view;

use gpui::{
    AppContext, Bounds, KeyBinding, Point, SharedString, TaskExt, TitlebarOptions, WindowBounds,
    WindowOptions, px, size,
};
use gpui_platform::application;

use crate::app::{KarasApp, Quit};
use crate::assets::{KarasAssets, bundled_fonts};
use crate::components::register_input_keybindings;
use crate::macos_chrome::{install_dock_and_tray_icons, is_toolbar_copy};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = match args.first().map(String::as_str) {
        Some("workspace") => Some(karas_core::workspace_cli::run(&args[1..])),
        Some("topic") => Some(karas_core::topic_cli::run(&args[1..])),
        Some("skill") => Some(karas_core::skills::run(&args[1..])),
        _ => None,
    };
    match command {
        Some(Ok(text)) => return println!("{text}"),
        Some(Err(err)) => {
            eprintln!("{err:#}");
            std::process::exit(1);
        }
        None => {}
    }
    karas_core::logging::init();
    std::thread::spawn(karas_core::far::remove_left_behind);
    application()
        .with_assets(KarasAssets)
        .run(move |cx| {
            // Load bundled JetBrains Mono Nerd Font (Regular + Bold) into GPUI text system.
            if let Err(err) = cx.text_system().add_fonts(bundled_fonts()) {
                log::error!("the bundled fonts can't be used: {err:#}");
            }
            register_input_keybindings(cx);
            cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
            cx.on_action(|_: &Quit, cx| cx.quit());
            install_dock_and_tray_icons();
            cx.intercept_keystrokes(|event, _, cx| {
                let ks = &event.keystroke;
                if ks.key == "c" && ks.modifiers.platform && is_toolbar_copy() {
                    cx.stop_propagation();
                }
            })
            .detach();

            let (init_cfg, _, _) = karas_core::config::load_config_checked(karas_core::i18n::detect_lang());
            let init_gap = (init_cfg.map(|c| c.pane_gap).unwrap_or(0) as f32).min(16.0);
            let init_border = if init_gap > 0.0 { 1.0 } else { 0.0 };
            let tl_pos = Point::new(
                px(init_gap + init_border + 14.0),
                px(init_gap + init_border + 14.5),
            );

            let bounds = Bounds::centered(None, size(px(1440.0), px(900.0)), cx);
            let window_opts = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some(SharedString::from(karas_core::APP_NAME)),
                    appears_transparent: true,
                    traffic_light_position: Some(tl_pos),
                }),
                ..Default::default()
            };
            cx.open_window(window_opts, move |window, cx| {
                cx.new(|cx| KarasApp::new(window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
