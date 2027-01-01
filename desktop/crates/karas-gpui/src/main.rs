mod app;
mod assets;
mod backdrop;
mod background;
mod browser;
mod chat_selection;
mod chat_view;
mod coloring;
mod column;
mod command;
mod components;
mod composer_extras;
mod copy_button;
mod dialog;
mod dictation;
mod fade;
mod files_panel;
mod glide;
mod image_cache;
mod macos_chrome;
mod mark;
mod markdown;
mod mascot;
mod mermaid;
mod motion;
mod notes_view;
mod notice_bar;
mod opening;
mod openui_view;
mod phones_page;
mod picture_viewer;
mod reply;
mod review_view;
mod rich_media;
mod selection_bar;
mod settings_modal;
mod side_chat;
mod sidebar;
mod status;
mod sketches;
mod step_text;
mod steps;
mod terminal_links;
mod terminal_view;
mod theme;
mod topic_view;
mod trigger_card;
mod trigger_icon;
mod trigger_list;
mod workspace_bar;

use futures::StreamExt;
use gpui::{
    AppContext, Bounds, Point, SharedString, TaskExt, TitlebarOptions, WindowBounds, WindowOptions,
    px, size,
};
use gpui_platform::application;

use crate::app::{KarasApp, Quit};
use crate::assets::{KarasAssets, bundled_fonts};
use crate::command::Command;
use crate::components::register_input_keybindings;
use crate::macos_chrome::{
    ignore_toolbar_keys, install_dock_and_tray_icons, wants_less_motion, watch_menus,
};

const HELP: &str = "\
Karas shows and starts sessions of coding agents. Without a command it opens its window.

Usage: Karas <command>

  workspace   arrange the sidebar's workspaces, and start sessions in one
  topic       group chats of agents
  memory      what a bot keeps between its sessions
  trigger     wake a bot from a script
  skill       what agents can learn about Karas
  app         tell the open window to do something

`Karas <command> help` has the rest.";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = match args.first().map(String::as_str) {
        Some("workspace") => Some(karas_core::cli::workspace_cli::run(&args[1..])),
        Some("topic") => Some(karas_core::cli::topic_cli::run(&args[1..])),
        Some("memory") => Some(karas_core::cli::memory_cli::run(&args[1..])),
        Some("trigger") => Some(karas_core::bots::triggers::run(&args[1..])),
        Some("skill") => Some(karas_core::agents::skills::run(&args[1..])),
        Some("app") => Some(command::run_for_agent(&args[1..])),
        Some("help" | "--help" | "-h") => Some(Ok(HELP.to_string())),
        // macOS has arguments of its own for apps, with one dash.
        Some(other) if other.starts_with("--") || !other.starts_with('-') => {
            Some(Err(anyhow::anyhow!("unknown command {other:?}\n\n{HELP}")))
        }
        _ => None,
    };
    match command {
        Some(Ok(text)) => return println!("{text}"),
        Some(Err(err)) => {
            eprintln!("{err:#}");
            std::process::exit(karas_core::bots::triggers::exit_code(&err));
        }
        None => {}
    }
    karas_core::system::logging::init();
    std::thread::spawn(karas_core::herdr::far::remove_left_behind);
    let app = application().with_assets(KarasAssets);
    let (tell, mut links) = futures::channel::mpsc::unbounded();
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
