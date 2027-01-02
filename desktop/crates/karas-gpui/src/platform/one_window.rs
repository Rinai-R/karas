//! Opening Karas a second time brings its window to the front, and may say what to do in it. macOS
//! sees to that itself, and hands over the links.

use futures::channel::mpsc::UnboundedSender;

/// Stands for no link: the window is only to come to the front.
pub const SHOW: &str = "";

/// Whether the window is open already and was told. Else this one is told from now on what others
/// are started with.
#[cfg(target_os = "macos")]
pub fn has_told_another(_: &[String], _: UnboundedSender<String>) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub fn has_told_another(args: &[String], tell: UnboundedSender<String>) -> bool {
    use karas_core::system::window::{Door, ask};

    use crate::command::{Command, run_in_window};

    let door = match Door::open() {
        Ok(Some(door)) => door,
        Ok(None) => {
            let_it_come_forward();
            if let Err(err) = ask(args) {
                log::error!("Karas is open and can't be told: {err:#}");
                eprintln!("{err:#}");
            }
            return true;
        }
        Err(err) => {
            log::warn!("another start of Karas opens another window: {err}");
            return false;
        }
    };
    let tell = move |link: &str| tell.unbounded_send(link.to_string()).map_err(anyhow::Error::from);
    if let Some(link) = args.first().filter(|link| Command::of_link(link).is_some()) {
        let _ = tell(link);
    }
    let answer = move |words: &[String]| match words.split_first() {
        None => tell(SHOW).map(|()| String::new()),
        Some((app, command)) if app == "app" => run_in_window(command, &tell),
        Some((link, _)) => {
            anyhow::ensure!(Command::of_link(link).is_some(), "{link} leads nowhere");
            tell(link)?;
            Ok(String::new())
        }
    };
    let listens = std::thread::Builder::new().name("window".into()).spawn(move || door.answer(answer));
    if let Err(err) = listens {
        log::warn!("another start of Karas won't be heard: {err}");
    }
    false
}

/// Windows only lets the program in front bring another there, which now is this one.
#[cfg(windows)]
fn let_it_come_forward() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
    // SAFETY: it takes a number. If it fails, the window blinks in the taskbar instead.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

#[cfg(target_os = "linux")]
fn let_it_come_forward() {}
