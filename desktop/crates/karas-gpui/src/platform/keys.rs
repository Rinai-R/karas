//! Shortcuts go with ⌘ on a Mac and with Ctrl elsewhere. There most of Ctrl belongs to the program
//! in a terminal that has the keyboard, and Karas takes Ctrl+Shift with the same letter.

use gpui::{Action, KeyBinding, Modifiers};

const ON_MAC: bool = cfg!(target_os = "macos");

/// One of two texts that name keys: for a Mac and for the others.
pub const fn on_mac_or_else(mac: &'static str, other: &'static str) -> &'static str {
    if ON_MAC { mac } else { other }
}

/// What a terminal is to the bindings of keys.
pub const TERMINAL: &str = "KarasTerminal";

/// Whether the key of shortcuts is held, maybe with others.
pub fn is_held(held: &Modifiers) -> bool {
    if ON_MAC { held.platform } else { held.control }
}

/// Whether it is held and nothing else is.
pub fn is_held_alone(held: &Modifiers) -> bool {
    *held == if ON_MAC { Modifiers::command() } else { Modifiers::control() }
}

/// Whether what is held makes a shortcut of a letter in a terminal.
pub fn is_held_in_terminal(held: &Modifiers) -> bool {
    if ON_MAC { held.platform } else { *held == Modifiers::control_shift() }
}

/// A shortcut of the app, given as on a Mac, such as `cmd-shift-t`.
pub fn bind(keys: &str, action: impl Action + Clone, all: &[&str]) -> Vec<KeyBinding> {
    let (anywhere, in_terminal) = if ON_MAC { (true, None) } else { in_terminal(keys, all) };
    let outside = format!("!{TERMINAL}");
    let here = KeyBinding::new(bound(keys), action.clone(), (!anywhere).then_some(&*outside));
    let there = in_terminal.map(|keys| KeyBinding::new(bound(&keys), action, Some(TERMINAL)));
    [here].into_iter().chain(there).collect()
}

/// As GPUI takes them on this system. They are bound once, for as long as Karas runs.
pub fn bound(keys: &str) -> &'static str {
    keys.replace("cmd", on_mac_or_else("cmd", "ctrl")).leak()
}

/// Whether these work in a terminal as well, and else which do there, unless they are among `all`.
fn in_terminal(keys: &str, all: &[&str]) -> (bool, Option<String>) {
    // `cmd-` and one key, which a terminal has a control character for.
    let Some(key) = keys.strip_prefix("cmd-").filter(|key| key.len() == 1) else { return (true, None) };
    let is_letter = key.starts_with(|key: char| key.is_ascii_lowercase());
    if !is_letter && !["[", "]", "\\", "/"].contains(&key) {
        return (true, None);
    }
    let other = format!("cmd-shift-{key}");
    (false, Some(other).filter(|other| is_letter && !all.contains(&other.as_str())))
}

/// How a shortcut is shown, which is given as on a Mac.
pub fn shown(keys: &str) -> String {
    shown_on(ON_MAC, keys)
}

fn shown_on(mac: bool, keys: &str) -> String {
    const HELD: [(&str, &str, &str); 3] = [("cmd", "⌘", "Ctrl+"), ("shift", "⇧", "Shift+"), ("alt", "⌥", "Alt+")];
    let (held, key) = match keys.strip_suffix("--") {
        Some(held) => (held, "-"),
        None => keys.rsplit_once('-').unwrap_or(("", keys)),
    };
    let mut shown = String::new();
    for (name, sign, word) in HELD {
        if held.split('-').any(|held| held == name) {
            shown.push_str(if mac { sign } else { word });
        }
    }
    match key {
        "up" => shown.push('↑'),
        "down" => shown.push('↓'),
        "=" => shown.push('+'),
        "enter" => shown.push_str(if mac { "↵" } else { "Enter" }),
        key => shown.push_str(&key.to_uppercase()),
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_are_shown_as_on_the_keyboard_in_front() {
        for (keys, mac, other) in [
            ("cmd-alt-s", "⌘⌥S", "Ctrl+Alt+S"),
            ("cmd-shift-,", "⌘⇧,", "Ctrl+Shift+,"),
            ("cmd-=", "⌘+", "Ctrl++"),
            ("cmd--", "⌘-", "Ctrl+-"),
            ("cmd-enter", "⌘↵", "Ctrl+Enter"),
            ("shift-enter", "⇧↵", "Shift+Enter"),
        ] {
            assert_eq!((shown_on(true, keys).as_str(), shown_on(false, keys).as_str()), (mac, other));
        }
    }

    #[test]
    fn what_a_terminal_has_a_use_for_is_left_to_it() {
        let all = ["cmd-p", "cmd-shift-p", "cmd-b"];
        assert_eq!(in_terminal("cmd-b", &all), (false, Some("cmd-shift-b".to_string())));
        assert_eq!(in_terminal("cmd-p", &all), (false, None), "that is another command");
        assert_eq!(in_terminal("cmd-[", &all), (false, None), "that is Escape");
        for keys in ["cmd-,", "cmd-=", "cmd-shift-p", "cmd-alt-s", "cmd-alt-up"] {
            assert_eq!(in_terminal(keys, &all), (true, None), "{keys}");
        }
    }
}
