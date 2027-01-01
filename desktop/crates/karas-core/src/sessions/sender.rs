//! Who is behind a message that came with `hc send`.

use crate::bots::workspace::{KarasBot, KarasProfileSession, KarasWorkspaceFile};
use crate::herdr::{HerdrPane, HerdrSnapshot};

/// Another session or a bot that sent a message.
#[derive(Debug, Clone, PartialEq)]
pub struct Sender<'a> {
    pub name: String,
    /// Only if the bot itself sent it, and not a session it looks after.
    pub bot: Option<&'a KarasBot>,
    /// Its session, if that is still there.
    pub pane: Option<&'a HerdrPane>,
}

impl<'a> Sender<'a> {
    /// `from` is what the message says, such as `t7` or `t7 review`, and `machine` where the
    /// session runs that got it, unless that is this one: addresses are told as seen from there.
    pub fn find(
        from: &str,
        machine: Option<&str>,
        sessions: &'a HerdrSnapshot,
        workspace: &'a KarasWorkspaceFile,
    ) -> Self {
        let from = from.trim();
        let (told, called) = from.split_once(' ').unwrap_or((from, ""));
        let address = match (machine, told.split_once('/')) {
            (None, _) => Some(told.to_string()),
            (Some(machine), None) => Some(format!("{machine}/{told}")),
            (Some(_), Some((host, local))) if host == sessions.host_name => Some(local.to_string()),
            // A third machine, which may go by another name here.
            (Some(_), Some(_)) => None,
        };
        let at = |address: &str| sessions.panes.iter().find(|p| p.address == address);
        let here = address.as_deref().and_then(at);
        // It may have been archived since, and woken in another terminal.
        let known = |s: &&KarasProfileSession| {
            let is_it = |known: &str| Some(known.strip_prefix("hc:").unwrap_or(known)) == address.as_deref();
            is_it(&s.address) && s.kept().is_some() || s.was.iter().any(|was| is_it(was))
        };
        let moved = if here.is_none() { workspace.sessions.iter().find(known) } else { None };
        let pane = here.or_else(|| at(moved?.address.strip_prefix("hc:").unwrap_or(&moved?.address)));
        // Bots start new sessions now and then, so the one that sent this may be over.
        let bot = workspace
            .sessions
            .iter()
            .filter(|s| {
                let known = s.address.strip_prefix("hc:").unwrap_or(&s.address);
                !s.owner.is_empty() && Some(known) == address.as_deref()
            })
            .max_by_key(|s| s.created)
            .filter(|s| s.home || s.woken)
            .and_then(|s| workspace.bots.iter().find(|bot| bot.id == s.owner));
        let name = match (bot, pane) {
            (Some(bot), _) => bot.name.clone(),
            (None, Some(pane)) => pane.conversation_title(),
            (None, None) if let Some(moved) = moved => moved.title.clone(),
            (None, None) if !called.is_empty() => called.to_string(),
            (None, None) => told.to_string(),
        };
        Self { name, bot, pane }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sender_is_named_by_its_bot_its_title_or_else_its_terminal() {
        let pane = |address: &str, title: &str| HerdrPane {
            address: address.into(),
            title: title.into(),
            ..Default::default()
        };
        let sessions = HerdrSnapshot {
            host_name: "mac".into(),
            panes: vec![pane("t1", "Plans"), pane("t2", "Shop"), pane("t3", "Notes"), pane("box/t2", "Far")],
            ..Default::default()
        };
        let of_ann = |address: &str, home: bool, created: i64| KarasProfileSession {
            owner: "ann".into(),
            address: address.into(),
            home,
            created,
            ..Default::default()
        };
        let workspace = KarasWorkspaceFile {
            bots: vec![KarasBot { id: "ann".into(), name: "Ann".into(), ..Default::default() }],
            sessions: vec![
                of_ann("hc:t1", true, 5),
                of_ann("t9", true, 1),
                // It was the bot's own once, and is one it looks after now.
                of_ann("t3", true, 1),
                of_ann("t3", false, 2),
                KarasProfileSession { woken: true, ..of_ann("t8", false, 1) },
            ],
            ..Default::default()
        };
        let find = |from: &str, machine: Option<&str>| {
            let found = Sender::find(from, machine, &sessions, &workspace);
            (found.name, found.bot.is_some(), found.pane.map(|p| p.address.as_str()))
        };
        let is = |name: &str, bot: bool, pane| (name.to_string(), bot, pane);

        assert_eq!(find("t1", None), is("Ann", true, Some("t1")));
        assert_eq!(find("t9 plans", None), is("Ann", true, None));
        assert_eq!(find("t8", None), is("Ann", true, None));
        assert_eq!(find("t2 checkout", None), is("Shop", false, Some("t2")));
        assert_eq!(find("t3", None), is("Notes", false, Some("t3")));
        assert_eq!(find("t7 my review", None), is("my review", false, None));
        assert_eq!(find("t7", None), is("t7", false, None));
        assert_eq!(find("box/t2", None), is("Far", false, Some("box/t2")));
        // What a session on another machine was told.
        assert_eq!(find("t2", Some("box")), is("Far", false, Some("box/t2")));
        assert_eq!(find("mac/t2", Some("box")), is("Shop", false, Some("t2")));
        assert_eq!(find("t1", Some("box")), is("t1", false, None));
        assert_eq!(find("third/t1", Some("box")), is("third/t1", false, None));
    }
}
