// The commands are in a program of their own there, see `karas-cli`.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod app;
mod chat;
mod command;
mod content;
mod inspector;
mod picture;
mod platform;
mod settings;
mod sidebar;
mod terminal;
mod ui;

use futures::StreamExt;
use gpui::{
    AppContext, Bounds, Point, SharedString, TaskExt, TitlebarOptions, WindowBounds,
    WindowDecorations, WindowOptions, px, size,
};
use gpui_platform::application;
use karas_core::cli;

use crate::app::{KarasApp, Quit, come_forward};
use crate::command::Command;
use crate::platform::console::use_console_of_caller;
use crate::platform::frame::first_size;
use crate::platform::macos_chrome::{
    ignore_toolbar_keys, install_dock_and_tray_icons, wants_less_motion, watch_menus,
};
use crate::platform::one_window::{SHOW, has_told_another};
use crate::ui::assets::{KarasAssets, bundled_fonts, window_icon};
use crate::ui::components::register_input_keybindings;

/// As in `package-macos.sh`.
const APP_ID: &str = if karas_core::STABLE { "cn.rinai.karas.gpui" } else { "cn.rinai.karas.gpui.dev" };

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        use_console_of_caller();
    }
    let answer = cli::run(&args).or_else(|| match args.first().map(String::as_str) {
        Some("app") => Some(command::run_for_agent(&args[1..])),
        Some(link) if Command::of_link(link).is_some() => None,
        // macOS has arguments of its own for apps, with one dash.
        Some(other) if other.starts_with("--") || !other.starts_with('-') => {
            Some(Err(anyhow::anyhow!("unknown command {other:?}\n\n{}", cli::HELP)))
        }
        _ => None,
    });
    if let Some(answer) = answer {
        return cli::tell(answer);
    }
    karas_core::system::logging::init();
    let (tell, mut links) = futures::channel::mpsc::unbounded();
    if has_told_another(&args, tell.clone()) {
        return;
    }
    std::thread::spawn(karas_core::herdr::far::remove_left_behind);
    let app = application().with_assets(KarasAssets);
    app.on_open_urls(move |urls| {
        for url in urls {
            // Nobody listens once the window is gone.
            let _ = tell.unbounded_send(url);
        }
    });
    app.run(move |cx| {
        // Load bundled JetBrains Mono Nerd Font (Regular + Bold) into GPUI text system.
        if let Err(err) = cx.text_system().add_fonts(bundled_fonts()) {
            log::error!("the bundled fonts can't be used: {err:#}");
        }
        // macOS has it from the package.
        #[cfg(windows)]
        cx.set_app_identity(APP_ID, karas_core::APP_NAME);
        register_input_keybindings(cx);
        command::bind_keys(cx);
        cx.on_action(|_: &Quit, cx| cx.quit());
        install_dock_and_tray_icons();
        watch_menus();
        ignore_toolbar_keys(cx);
        cx.set_reduce_motion(wants_less_motion());

        let (init_cfg, _, _) = karas_core::system::config::load_config_checked(karas_core::system::i18n::detect_lang());
        let init_gap = (init_cfg.map(|c| c.pane_gap).unwrap_or(0) as f32).min(16.0);
        let init_border = if init_gap > 0.0 { 1.0 } else { 0.0 };
        let tl_pos = Point::new(
            px(init_gap + init_border + 14.0),
            px(init_gap + init_border + 14.5),
        );

        let bounds = Bounds::centered(None, first_size(size(px(1440.0), px(900.0)), cx), cx);
        let window_opts = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(SharedString::from(karas_core::APP_NAME)),
                appears_transparent: true,
                traffic_light_position: Some(tl_pos),
            }),
            // Only on Linux, where a desktop may draw a title bar of its own otherwise.
            window_decorations: Some(WindowDecorations::Client),
            app_id: Some(APP_ID.to_string()),
            icon: window_icon(),
            ..Default::default()
        };
        let window =
            cx.open_window(window_opts, |window, cx| cx.new(|cx| KarasApp::new(window, cx)));
        cx.spawn(async move |cx| {
            let window = window.await?;
            window.update(cx, |_, window, cx| {
                // It is set in another app, so it can't have changed while this one was in front.
                cx.observe_window_activation(window, |_, _, cx| cx.set_reduce_motion(wants_less_motion()))
                    .detach();
            })?;
            while let Some(link) = links.next().await {
                match Command::of_link(&link) {
                    None if link == SHOW => window.update(cx, |_, window, cx| come_forward(window, cx))?,
                    Some(command) => {
                        window.update(cx, |app, window, cx| app.follow_link(command, window, cx))?;
                    }
                    None => log::warn!("a link that leads nowhere was opened: {link}"),
                }
            }
            anyhow::Ok(())
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
