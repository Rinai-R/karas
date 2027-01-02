//! Sessions nobody has used for a while sleep: their agent is quit where it is, which frees its
//! memory, and the next message starts it again. Nothing else about them changes.

use anyhow::{Context, Result, bail, ensure};

use crate::bots::topic::{Topic, Topics};
use crate::bots::workspace::{KarasWorkspaceFile, load_workspace};
use crate::herdr::keeper::Falling;
use crate::herdr::{AgentStart, HerdrClient, HerdrPane, HerdrSnapshot};
use crate::sessions::archive::{MOVED_ON, QUEUED, RUNS, in_use, model_of, runs_below};
use crate::sessions::outbox::{Outbox, Ride};
use crate::system::i18n::{Trouble, TroubleWith};
use crate::transcript::TranscriptStore;

const SLEEPS: Trouble = Trouble("it sleeps already", "它已经在休眠");
const NO_PLACE: Trouble = Trouble(
    "its agent can't be started again in the same place",
    "它的智能体没法在原处重新启动",
);
const LEADS: Trouble = Trouble("it is the main session of a bot", "它是机器人的主会话");
const HELPED: Trouble = Trouble("a session it started is at work", "它启动的会话还在工作");
const AWAITED: Trouble = Trouble("another session waits for it", "另一个会话在等它");

/// Why a session can't sleep now, by what the core and the files tell of it. What only the window
/// knows, such as drafts, is not in here.
pub fn stays_awake(
    pane: &HerdrPane,
    sessions: &HerdrSnapshot,
    file: &KarasWorkspaceFile,
    topics: &[Topic],
) -> Option<Trouble> {
    if pane.asleep {
        return Some(SLEEPS);
    }
    if !pane.can_sleep {
        return Some(NO_PLACE);
    }
    // Its workers write to it at any time.
    if file.bot_at(&pane.address).is_some() {
        return Some(LEADS);
    }
    let at_work = |p: &HerdrPane| p.is_working() || p.background > 0;
    if sessions.panes.iter().any(|p| p.started_by.contains(&pane.address) && at_work(p)) {
        return Some(HELPED);
    }
    in_use(pane, sessions, topics)
}

/// Whether a program waits for the session at `address` with `hc wait`, by what
/// `ps -axo command=` printed.
fn is_awaited(ps: &str, address: &str) -> bool {
    ps.lines().any(|line| {
        let mut words = line.split_whitespace();
        let is_hc = words.next().is_some_and(|program| program.rsplit('/').next() == Some("hc"));
        is_hc && words.next() == Some("wait") && words.any(|word| word == address)
    })
}

/// A session that is ready to sleep, as it was seen. Its agent is still there.
#[must_use]
pub struct Drowsy {
    sleep: Sleep,
    pane: HerdrPane,
    falling: Falling,
    /// Nothing is sent to it as long as there is this.
    _ride: Ride,
}

/// What is needed to put sessions to sleep.
#[derive(Clone)]
pub struct Sleep {
    pub client: HerdrClient,
    pub outbox: Outbox,
}

impl Sleep {
    /// The session as it is now. Fails if it has to stay awake, or isn't as in `pane` anymore.
    fn look(&self, transcripts: &TranscriptStore, pane: &HerdrPane) -> Result<(HerdrPane, KarasWorkspaceFile)> {
        let mut sessions = self.client.fetch_snapshot()?;
        transcripts.mark_last_turns(&mut sessions.panes);
        let file = load_workspace()?.0;
        let topics = Topics::new(self.client.clone()).list()?;
        let now = sessions.panes.iter().find(|p| p.address == pane.address).context(MOVED_ON)?;
        if let Some(why) = stays_awake(now, &sessions, &file, &topics) {
            bail!(why);
        }
        let same = now.turns == pane.turns
            && now.last_active_ms == pane.last_active_ms
            && now.session_id == pane.session_id;
        ensure!(same, MOVED_ON);
        Ok((now.clone(), file))
    }

    /// Gets the session of `pane`, as it was last seen, ready to sleep. Blocks on the core.
    pub fn prepare(&self, transcripts: &TranscriptStore, pane: &HerdrPane) -> Result<Drowsy> {
        let ride = self.outbox.ride_if_free(pane).context(QUEUED)?;
        let (now, file) = self.look(transcripts, pane)?;
        if let Some(what) = runs_below(&self.client, &now)? {
            bail!(TroubleWith(RUNS, what));
        }
        let ps = std::process::Command::new("/bin/ps").args(["-axo", "command="]).output()?;
        ensure!(!is_awaited(&String::from_utf8_lossy(&ps.stdout), &now.address), AWAITED);
        let (model, effort) = model_of(transcripts, &now)?;
        // Where a trigger woke a bot, it is the bot itself.
        let bot = file.bot_itself_at(&now.address);
        let record = file.sessions.iter().rfind(|s| s.is_still(&now));
        let start = AgentStart {
            cwd: now.cwd.clone(),
            agent: now.display_agent().to_string(),
            model,
            effort,
            instructions: bot
                .map(|bot| bot.base_prompt.clone())
                .or_else(|| record.map(|record| record.base_prompt.clone()))
                .unwrap_or_default(),
            bot: bot.map(|bot| bot.id.clone()).unwrap_or_default(),
            permission_mode: now.permission_mode.clone(),
            resume: now.session_id.clone(),
            ..Default::default()
        };
        let falling = self.client.prepare_sleep(&now.address, &start, now.last_active_ms)?;
        Ok(Drowsy { sleep: self.clone(), pane: now, falling, _ride: ride })
    }
}

impl Drowsy {
    /// Has its agent quit, unless something happened meanwhile or there is a reason `why` not that
    /// only the window knows. Then it goes on as before. Gives the memory that freed, in bytes.
    /// Blocks on the agent.
    pub fn fall_asleep(self, transcripts: &TranscriptStore, why: Option<Trouble>) -> Result<u64> {
        let Self { sleep, pane, falling, _ride } = self;
        let stays = match why {
            Some(why) => Err(why.into()),
            None => sleep.look(transcripts, &pane).map(|_| ()),
        };
        if let Err(why) = stays {
            falling.stay();
            return Err(why);
        }
        let freed = falling.quit()?;
        log::info!("{} sleeps, which freed {} MB", pane.address, freed >> 20);
        Ok(freed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bots::workspace::{KarasBot, KarasProfileSession};

    #[test]
    fn a_session_stays_awake_for_each_reason_there_is() {
        let quiet = |address: &str| HerdrPane {
            id: format!("hc:{address}"),
            address: address.into(),
            agent: "omp".into(),
            session_id: "s".into(),
            status: "done".into(),
            can_sleep: true,
            ..Default::default()
        };
        let file = KarasWorkspaceFile {
            bots: vec![KarasBot { id: "ann".into(), ..Default::default() }],
            sessions: vec![KarasProfileSession::of_bot("ann", "", true, "home")],
            ..Default::default()
        };
        let why = |address: &str, change: &dyn Fn(&mut HerdrPane, &mut HerdrPane)| {
            let (mut pane, mut other) = (quiet(address), quiet("t9"));
            other.started_by = vec!["t5".into(), address.into()];
            change(&mut pane, &mut other);
            stays_awake(&pane, &HerdrSnapshot { panes: vec![pane.clone(), other], ..Default::default() }, &file, &[])
        };
        // One that it started is there, but done. That would keep it from the archive.
        assert_eq!(why("t1", &|_, _| {}), None);
        assert_eq!(why("home", &|_, _| {}), Some(LEADS));
        assert_eq!(why("t1", &|pane, _| pane.asleep = true), Some(SLEEPS));
        assert_eq!(why("t1", &|pane, _| pane.can_sleep = false), Some(NO_PLACE));
        assert_eq!(why("t1", &|_, other| other.status = "working".into()), Some(HELPED));
        assert_eq!(why("t1", &|_, other| other.background = 1), Some(HELPED));
        assert!(why("t1", &|pane, _| pane.status = "working".into()).is_some());
        assert!(why("t1", &|pane, _| pane.session_id.clear()).is_some());
    }

    #[test]
    fn what_waits_for_a_session_is_found_among_the_programs() {
        let ps = "/sbin/launchd\n/opt/bin/hc wait t38 --timeout 3400 --json\nhc wait --children all\nvim t7 wait\n";
        assert!(is_awaited(ps, "t38"));
        assert!(!is_awaited(ps, "t3") && !is_awaited(ps, "t7") && !is_awaited(ps, "t9"));
    }
}
