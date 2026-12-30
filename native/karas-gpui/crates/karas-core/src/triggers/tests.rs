use std::sync::atomic::{AtomicI64, Ordering};

use anyhow::anyhow;

use super::*;

/// A Tuesday, 8:00 in Shanghai.
const MORNING: &str = "2027-01-05T00:00:00Z";
const MINUTE: i64 = 60 * SECOND;

fn ms(at: &str) -> i64 {
    at.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}

/// A settings folder, a core's socket, and a clock that is set by hand.
struct Desk {
    dir: PathBuf,
    now: Arc<AtomicI64>,
    engine: Engine,
    view: View,
}

impl Desk {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("karas-triggers-{}", Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("work")).unwrap();
        let now = Arc::new(AtomicI64::new(ms(MORNING)));
        let view = View {
            core: Some(dir.join("core.sock")),
            bots: ["brief", "other"].map(|bot| (bot.to_string(), Main::None)).into(),
            sessions: HashMap::new(),
        };
        let engine = engine(&dir, "config", false, &now);
        Self { dir, now, engine, view }
    }

    /// As if Karas was quit, or crashed, and opened again.
    fn restart(&mut self) {
        self.engine = engine(&self.dir, "elsewhere", false, &self.now);
        self.engine = engine(&self.dir, "config", false, &self.now);
    }

    fn setup(&self, when: When) -> Setup {
        Setup {
            name: "Morning".into(),
            bot: "brief".into(),
            on: true,
            source: Source::Schedule(Schedule { when, timezone: "Asia/Shanghai".into() }),
            prompt: "Brief me.".into(),
            to_main: false,
            folder: self.dir.join("work").to_string_lossy().into_owned(),
            late_minutes: 240,
            waits: false,
            most_per_hour: 12,
        }
    }

    fn daily(&mut self) -> String {
        let setup = self.setup(When::Days { days: (1..=7).collect(), hour: 9, minute: 0 });
        self.engine.save(None, setup).unwrap()
    }

    fn every(&mut self, minutes: u32) -> String {
        let setup = self.setup(When::Every { minutes, most_runs: None, most_hours: None });
        self.engine.save(None, setup).unwrap()
    }

    fn change(&mut self, id: &str, change: impl FnOnce(&mut Setup)) {
        let mut setup = self.trigger(id).setup;
        change(&mut setup);
        self.engine.save(Some(id), setup).unwrap();
    }

    fn at(&mut self, at: &str) -> Vec<Job> {
        self.now.store(ms(at), Ordering::Relaxed);
        self.tick()
    }

    fn after(&mut self, passed: i64) -> Vec<Job> {
        self.now.fetch_add(passed, Ordering::Relaxed);
        self.tick()
    }

    fn tick(&mut self) -> Vec<Job> {
        self.engine.tick(&self.view).unwrap()
    }

    fn lands(&mut self, job: &Job, address: &str) {
        self.view.sessions.insert(address.into(), Session { busy: true, ..Default::default() });
        self.engine.finish(&job.run, Ok(Landed { address: address.into(), turn: 0 })).unwrap();
    }

    fn ends(&mut self, address: &str) {
        self.view.sessions.insert(address.into(), Session { turns: 1, ..Default::default() });
    }

    fn trigger(&mut self, id: &str) -> Trigger {
        self.engine.triggers().unwrap().into_iter().find(|t| t.id == id).unwrap()
    }

    /// The stages in the history, the oldest first, and how many each stands for.
    fn stages(&mut self, id: &str) -> Vec<(Stage, u32)> {
        self.trigger(id).state.runs.iter().map(|r| (r.stage, r.times)).collect()
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn engine(dir: &Path, config: &str, first: bool, now: &Arc<AtomicI64>) -> Engine {
    let now = now.clone();
    Engine::new(dir.join(config), first, Arc::new(move || now.load(Ordering::Relaxed)))
}

#[test]
fn a_daily_trigger_starts_a_session_once_a_day() {
    let mut desk = Desk::new();
    let id = desk.daily();
    assert_eq!(desk.trigger(&id).next(ms(MORNING)), Some(ms("2027-01-05T01:00:00Z")));
    assert!(desk.at("2027-01-05T00:59:59Z").is_empty());
    let jobs = desk.at("2027-01-05T01:00:00Z");
    let folder = desk.trigger(&id).setup.folder;
    assert_eq!(jobs.len(), 1);
    assert_eq!((jobs[0].bot.as_str(), &jobs[0].to), ("brief", &To::New { folder, main: false }));
    assert_eq!(jobs[0].text, "Brief me.\n\n[Karas event: Schedule · Morning · 2027-01-05T09:00:00+08:00]");
    assert!(desk.after(SECOND).is_empty());
    desk.lands(&jobs[0], "t1");
    assert!(desk.after(MINUTE).is_empty());
    assert_eq!(desk.stages(&id), [(Stage::Running, 1)]);
    desk.ends("t1");
    assert!(desk.after(MINUTE).is_empty());
    assert_eq!(desk.stages(&id), [(Stage::Done, 1)]);
    assert_eq!(desk.at("2027-01-06T01:00:00Z").len(), 1);
}

#[test]
fn a_restart_or_a_clock_set_back_repeats_nothing() {
    let mut desk = Desk::new();
    let id = desk.daily();
    let job = desk.at("2027-01-05T01:00:01Z").remove(0);
    desk.lands(&job, "t1");
    desk.restart();
    assert!(desk.after(SECOND).is_empty());
    assert_eq!(desk.stages(&id), [(Stage::Running, 1)]);
    desk.ends("t1");
    assert!(desk.at("2027-01-05T00:58:00Z").is_empty());
    desk.restart();
    assert!(desk.at("2027-01-05T01:00:00Z").is_empty() && desk.after(MINUTE).is_empty());
    assert_eq!(desk.stages(&id), [(Stage::Done, 1)]);
    // Nor does a clock that was far ahead keep it from going off.
    assert_eq!(desk.at("2031-01-05T01:00:00Z").len(), 1);
    assert!(desk.at("2027-01-06T00:59:59Z").is_empty());
    assert!(desk.at("2027-01-06T01:00:00Z").is_empty(), "the one before isn't over");
    assert_eq!(desk.stages(&id).last(), Some(&(Stage::Skipped, 1)));
}

#[test]
fn after_sleep_only_the_latest_time_is_made_up_for() {
    let mut desk = Desk::new();
    let id = desk.daily();
    // Opened on Friday at 11:00.
    desk.restart();
    let jobs = desk.at("2027-01-08T03:00:00Z");
    assert_eq!(jobs.len(), 1);
    assert!(jobs[0].text.contains("· 2027-01-08T09:00:00+08:00]\nIt starts late, at 2027-01-08T11:00:00+08:00."));
    assert_eq!(desk.stages(&id), [(Stage::Missed, 3), (Stage::Sending, 1)]);
    desk.lands(&jobs[0], "t1");
    desk.ends("t1");
    // On Saturday at 13:01 it is too late.
    assert!(desk.at("2027-01-09T05:00:01Z").is_empty());
    assert_eq!(desk.stages(&id).last(), Some(&(Stage::Missed, 1)));
    assert_eq!(desk.at("2027-01-10T01:00:00Z").len(), 1);
}

#[test]
fn what_was_cut_off_by_a_crash_is_unsure_and_not_done_again() {
    let mut desk = Desk::new();
    let id = desk.daily();
    assert_eq!(desk.at("2027-01-05T01:00:00Z").len(), 1);
    assert_eq!(desk.stages(&id), [(Stage::Sending, 1)]);
    desk.restart();
    assert!(desk.after(SECOND).is_empty() && desk.after(HOUR).is_empty());
    assert_eq!(desk.stages(&id), [(Stage::Unsure, 1)]);
    let trigger = desk.trigger(&id);
    assert!(trigger.trouble().unwrap().why.as_ref().unwrap().en.contains("may have run"));
    // The next day is another one.
    assert_eq!(desk.at("2027-01-06T01:00:00Z").len(), 1);
}

#[test]
fn an_answer_tells_failed_from_unsure() {
    let mut desk = Desk::new();
    let id = desk.every(5);
    let refused = RpcError { method: "terminal.run".into(), kind: "failed".into(), message: "no room".into() };
    let nobody = std::io::Error::from(std::io::ErrorKind::ConnectionRefused);
    for (err, stage) in [
        (anyhow::Error::from(refused), Stage::Failed),
        (anyhow::Error::from(nobody).context("failed to connect"), Stage::Failed),
        (anyhow!("herdr-core read failed"), Stage::Unsure),
        (anyhow::Error::from(LEFT_IN_INPUT), Stage::Unsure),
    ] {
        let job = desk.after(5 * MINUTE).remove(0);
        desk.engine.finish(&job.run, Err(err)).unwrap();
        assert_eq!(desk.stages(&id).last(), Some(&(stage, 1)));
    }
    // Nothing was typed into a session that turned out to ask something.
    let job = desk.after(5 * MINUTE).remove(0);
    desk.engine.finish(&job.run, Err(ASKS.into())).unwrap();
    assert!(desk.after(SECOND).is_empty());
    assert_eq!(desk.after(ASK_AGAIN)[0].run, job.run);
}

#[test]
fn only_one_karas_fires_and_the_packaged_one_goes_first() {
    let mut desk = Desk::new();
    desk.daily();
    assert!(desk.tick().is_empty() && desk.engine.fires());
    // Another one with a copy of the same triggers, and one with the same folder.
    std::fs::create_dir_all(desk.dir.join("copy")).unwrap();
    std::fs::copy(desk.dir.join("config/triggers.json"), desk.dir.join("copy/triggers.json")).unwrap();
    let mut copy = engine(&desk.dir, "copy", false, &desk.now);
    let mut same = engine(&desk.dir, "config", false, &desk.now);
    desk.now.store(ms("2027-01-05T01:00:00Z"), Ordering::Relaxed);
    assert!(copy.tick(&desk.view).unwrap().is_empty() && !copy.fires());
    assert!(same.tick(&desk.view).unwrap().is_empty() && !same.fires());
    let job = desk.tick().remove(0);

    // The packaged one opens, and waits for what is under way.
    let mut packaged = engine(&desk.dir, "packaged", true, &desk.now);
    assert!(packaged.tick(&desk.view).unwrap().is_empty() && !packaged.fires());
    assert!(desk.after(SECOND).is_empty() && desk.engine.fires());
    desk.lands(&job, "t1");
    desk.tick();
    assert!(!desk.engine.fires());
    packaged.tick(&desk.view).unwrap();
    assert!(packaged.fires());
    drop(packaged);
    desk.tick();
    assert!(desk.engine.fires());
    // A core of its own is no concern of the others.
    let view = View { core: Some(desk.dir.join("dev.sock")), ..desk.view.clone() };
    copy.tick(&view).unwrap();
    assert!(copy.fires() && desk.engine.fires());
    // But not if it has the same triggers.
    same.tick(&View { core: Some(desk.dir.join("other.sock")), ..desk.view.clone() }).unwrap();
    assert!(!same.fires());
    let link = desk.dir.join("link.sock");
    std::fs::write(desk.dir.join("core.sock"), "").unwrap();
    std::os::unix::fs::symlink(desk.dir.join("core.sock"), &link).unwrap();
    let mut linked = engine(&desk.dir, "linked", false, &desk.now);
    linked.tick(&View { core: Some(link), ..desk.view.clone() }).unwrap();
    assert!(!linked.fires());
}

#[test]
fn while_the_last_run_goes_on_the_next_is_left_out_or_waits() {
    let mut desk = Desk::new();
    let id = desk.every(30);
    let job = desk.after(30 * MINUTE).remove(0);
    desk.lands(&job, "t1");
    assert!(desk.after(30 * MINUTE).is_empty() && desk.after(30 * MINUTE).is_empty());
    assert_eq!(desk.stages(&id), [(Stage::Running, 1), (Stage::Skipped, 2)]);

    desk.change(&id, |setup| setup.waits = true);
    assert!(desk.after(30 * MINUTE).is_empty() && desk.after(30 * MINUTE).is_empty());
    assert_eq!(desk.stages(&id)[2..], [(Stage::Waiting, 2)]);
    desk.ends("t1");
    assert_eq!(desk.after(MINUTE).len(), 1);
    assert_eq!(desk.stages(&id), [(Stage::Done, 1), (Stage::Skipped, 2), (Stage::Sending, 2)]);
}

#[test]
fn a_session_that_fails_never_begins_or_is_closed_ends_the_run() {
    let mut desk = Desk::new();
    let id = desk.every(60);
    let run = |desk: &mut Desk, session: Option<Session>, wait: i64| {
        let job = desk.after(HOUR).remove(0);
        desk.lands(&job, "t1");
        match session {
            Some(session) => drop(desk.view.sessions.insert("t1".into(), session)),
            None => drop(desk.view.sessions.remove("t1")),
        }
        desk.after(wait);
        let trigger = desk.trigger(&id);
        let run = trigger.state.runs.last().unwrap().clone();
        (run.stage, run.why.map(|why| why.en).unwrap_or_default())
    };
    let failed = Session { turns: 1, error: "out of quota".into(), ..Default::default() };
    assert_eq!(run(&mut desk, Some(failed), SECOND), (Stage::Failed, "out of quota".into()));
    let from_before = Session { error: "out of quota".into(), ..Default::default() };
    assert_eq!(run(&mut desk, Some(from_before), SECOND).0, Stage::Running);
    desk.ends("t1");
    desk.after(SECOND);
    assert_eq!(run(&mut desk, Some(Session::default()), 11 * MINUTE).0, Stage::Unsure);
    assert_eq!(run(&mut desk, None, 31 * SECOND), (Stage::Done, "its session was closed".into()));
}

#[test]
fn the_main_session_gets_it_once_it_is_free() {
    let mut desk = Desk::new();
    let id = desk.daily();
    desk.change(&id, |setup| setup.to_main = true);
    let other = desk.daily();
    desk.change(&other, |setup| setup.to_main = true);
    desk.view.bots.insert("brief".into(), Main::Busy);
    assert!(desk.at("2027-01-05T01:00:00Z").is_empty());
    assert_eq!(desk.stages(&id), [(Stage::Waiting, 1)]);
    desk.restart();
    desk.view.bots.insert("brief".into(), Main::Free("t9".into()));
    let jobs = desk.after(MINUTE);
    // The second would find it busy with the first.
    assert_eq!(jobs.iter().map(|job| &job.to).collect::<Vec<_>>(), [&To::Session("t9".into())]);
    assert_eq!(desk.stages(&other), [(Stage::Waiting, 1)]);
    // It is busy until it is too late.
    desk.view.bots.insert("brief".into(), Main::Busy);
    desk.after(MINUTE);
    assert!(desk.after(4 * HOUR).is_empty());
    let trigger = desk.trigger(&other);
    let run = trigger.state.runs.last().unwrap();
    assert_eq!((run.stage, run.why.as_ref().unwrap().en.as_str()), (Stage::Missed, MAIN_BUSY.0));

    // Without one, it is started.
    desk.change(&other, |setup| setup.source = desk_every(5));
    desk.view.bots.insert("brief".into(), Main::None);
    let jobs = desk.after(5 * MINUTE);
    assert!(matches!(&jobs[0].to, To::New { main: true, .. }));
}

fn desk_every(minutes: u32) -> Source {
    let when = When::Every { minutes, most_runs: None, most_hours: None };
    Source::Schedule(Schedule { when, timezone: String::new() })
}

#[test]
fn what_waits_is_cancelled_when_its_trigger_is_turned_off_or_moved() {
    type Change = fn(&mut Setup);
    let changes: [(Change, bool); 5] = [
        (|setup| setup.on = false, true),
        (|setup| setup.bot = "other".into(), true),
        (|setup| setup.source = desk_every(5), true),
        (|setup| setup.to_main = false, true),
        // Neither its words nor its name have to do with it.
        (|setup| (setup.prompt, setup.name) = ("Be short.".into(), String::new()), false),
    ];
    for (change, cancelled) in changes {
        let mut desk = Desk::new();
        let id = desk.daily();
        desk.change(&id, |setup| setup.to_main = true);
        desk.view.bots.insert("brief".into(), Main::Busy);
        desk.at("2027-01-05T01:00:00Z");
        desk.change(&id, change);
        desk.view.bots.insert("brief".into(), Main::Free("t9".into()));
        let jobs = desk.after(MINUTE);
        if cancelled {
            assert!(jobs.is_empty());
            assert_eq!(desk.stages(&id), [(Stage::Cancelled, 1)]);
        } else {
            assert!(jobs[0].text.starts_with("Be short."));
        }
    }
}

#[test]
fn what_was_handed_over_can_be_stopped_until_it_is_carried_out() {
    let mut desk = Desk::new();
    let id = desk.daily();
    let job = desk.at("2027-01-05T01:00:00Z").remove(0);
    desk.engine.turn(&id, false).unwrap();
    assert!(!desk.engine.begin(&job.run).unwrap());
    assert_eq!(desk.stages(&id), [(Stage::Cancelled, 1)]);

    desk.engine.turn(&id, true).unwrap();
    let job = desk.at("2027-01-06T01:00:00Z").remove(0);
    desk.engine.remove_bot("brief").unwrap();
    assert!(!desk.engine.begin(&job.run).unwrap());

    // After that it is too late, and its session is followed as usual.
    let id = desk.daily();
    let job = desk.at("2027-01-07T01:00:00Z").remove(0);
    assert!(desk.engine.begin(&job.run).unwrap());
    desk.engine.turn(&id, false).unwrap();
    assert_eq!(desk.stages(&id), [(Stage::Sending, 1)]);
    desk.lands(&job, "t1");
    assert_eq!(desk.stages(&id), [(Stage::Running, 1)]);
}

#[test]
fn a_run_that_is_put_back_counts_once() {
    let mut desk = Desk::new();
    let setup = desk.setup(When::Every { minutes: 20, most_runs: Some(1), most_hours: None });
    let id = desk.engine.save(None, Setup { most_per_hour: 1, ..setup }).unwrap();
    let job = desk.after(20 * MINUTE).remove(0);
    assert!(desk.engine.begin(&job.run).unwrap());
    desk.engine.put_back(&job.run).unwrap();
    assert!(desk.tick().is_empty());
    assert_eq!(desk.after(ASK_AGAIN)[0].run, job.run);
    assert_eq!(desk.stages(&id), [(Stage::Sending, 1)]);
}

#[test]
fn a_deleted_bot_gets_nothing_and_its_triggers_go_with_it() {
    let mut desk = Desk::new();
    let id = desk.daily();
    desk.change(&id, |setup| setup.to_main = true);
    desk.view.bots.insert("brief".into(), Main::Busy);
    desk.at("2027-01-05T01:00:00Z");
    // Deleted by someone who doesn't know of triggers.
    let main = desk.view.bots.remove("brief").unwrap();
    assert!(desk.after(MINUTE).is_empty() && desk.at("2027-01-06T01:00:00Z").is_empty());
    assert_eq!(desk.stages(&id), [(Stage::Cancelled, 2)]);
    desk.view.bots.insert("brief".into(), main);
    let other = desk.daily();
    desk.change(&other, |setup| setup.bot = "other".into());
    desk.engine.remove_bot("brief").unwrap();
    let left: Vec<_> = desk.engine.triggers().unwrap().into_iter().map(|t| t.id).collect();
    assert_eq!(left, [other]);
}

#[test]
fn a_repeating_one_ends_at_its_limit() {
    for (most_runs, most_hours, times) in [(Some(2), None, 2), (None, Some(1), 3)] {
        let mut desk = Desk::new();
        let setup = desk.setup(When::Every { minutes: 20, most_runs, most_hours });
        let id = desk.engine.save(None, setup).unwrap();
        let mut ran = 0;
        for _ in 0..20 {
            for job in desk.after(10 * MINUTE) {
                desk.lands(&job, "t1");
                desk.ends("t1");
                ran += 1;
            }
        }
        assert_eq!(ran, times);
        let trigger = desk.trigger(&id);
        assert!(!trigger.setup.on && trigger.next(desk.engine.now()).is_none());
        // It counts anew when it is turned on again.
        desk.engine.turn(&id, true).unwrap();
        assert_eq!(desk.after(20 * MINUTE).len(), 1);
    }
}

#[test]
fn no_more_run_within_an_hour_than_allowed() {
    let mut desk = Desk::new();
    let id = desk.every(5);
    desk.change(&id, |setup| setup.most_per_hour = 3);
    let mut ran = 0;
    for _ in 0..12 {
        for job in desk.after(5 * MINUTE) {
            desk.lands(&job, "t1");
            desk.ends("t1");
            ran += 1;
        }
    }
    assert_eq!((ran, desk.stages(&id).last()), (3, Some(&(Stage::Limited, 9))));
    assert_eq!(desk.after(5 * MINUTE).len(), 1);

    // All together have a limit, too.
    let mut desk = Desk::new();
    for _ in 0..40 {
        desk.daily();
    }
    assert_eq!(desk.at("2027-01-05T01:00:00Z").len(), MOST_PER_HOUR);
}

#[test]
fn running_by_hand_and_trying_leave_the_schedule_alone() {
    let mut desk = Desk::new();
    let id = desk.daily();
    desk.change(&id, |setup| setup.on = false);
    let setup = desk.trigger(&id).setup;
    let preview = desk.engine.preview(Some(&id), &setup, &desk.view).unwrap();
    assert!(preview.text.ends_with("· 2027-01-05T08:00:00+08:00]") && preview.but.is_none());
    assert!(desk.tick().is_empty());
    assert_eq!(desk.stages(&id), [(Stage::Tried, 1)]);

    desk.engine.run_now(&id).unwrap();
    let job = desk.tick().remove(0);
    assert!(job.text.ends_with("The user started this by hand."));
    desk.lands(&job, "t1");
    let preview = desk.engine.preview(None, &setup, &View::default()).unwrap();
    assert_eq!(preview.but, Some(NO_BOT.into()));
    desk.engine.run_now(&id).unwrap();
    assert!(desk.tick().is_empty());
    assert_eq!(desk.stages(&id).last(), Some(&(Stage::Skipped, 1)));
}

fn event(key: &str, conversation: &str) -> Event {
    Event {
        key: key.into(),
        conversation: conversation.into(),
        kind: "comment".into(),
        at: 0,
        fields: vec![("Text".into(), format!("say {key}"))],
    }
}

#[test]
fn events_count_once_and_those_of_a_conversation_go_together() {
    let mut desk = Desk::new();
    let source = Source::Stream { template: "forge:activity".into(), config: Default::default() };
    let setup = Setup { source, ..desk.setup(When::Cron { expression: String::new() }) };
    let id = desk.engine.save(None, setup).unwrap();
    let take = |desk: &mut Desk, events: &[Event], cursor: &str| {
        desk.engine.take_events(&id, events.to_vec(), Some(cursor.into())).unwrap()
    };
    assert_eq!(take(&mut desk, &[event("a", "one"), event("b", "two"), event("a", "one")], "c1"), 2);
    assert!(desk.after(4 * SECOND).is_empty());
    // It is told again after a crash, with one more.
    desk.restart();
    assert_eq!(take(&mut desk, &[event("a", "one"), event("c", "one")], "c2"), 1);
    assert_eq!(desk.trigger(&id).state.cursor.as_deref(), Some("c2"));
    let jobs = desk.after(QUIET);
    assert_eq!(jobs.len(), 1, "one after the other");
    assert!(jobs[0].text.contains("forge:activity · comment · Morning"));
    assert!(jobs[0].text.contains("Text: say a\n\nText: say c\n>>>"));
    desk.lands(&jobs[0], "t1");
    assert!(desk.after(HOUR).is_empty());
    desk.ends("t1");
    let jobs = desk.after(SECOND);
    assert!(jobs[0].text.contains("say b"), "events don't get too old");
    desk.lands(&jobs[0], "t2");
    desk.ends("t2");
    desk.after(SECOND);

    // A stream of events doesn't put it off forever.
    let mut jobs = Vec::new();
    for at in 0..20 {
        take(&mut desk, &[event(&format!("more {at}"), "one")], "c3");
        jobs.extend(desk.after(4 * SECOND));
    }
    assert!(jobs[0].text.contains("say more 0\n"));
    desk.engine.turn(&id, false).unwrap();
    assert!(desk.engine.take_events(&id, vec![event("late", "one")], None).is_err());
}

#[test]
fn a_file_that_cant_be_read_is_left_alone() {
    let mut desk = Desk::new();
    let id = desk.daily();
    let file = desk.dir.join("config/triggers.json");
    std::fs::write(&file, "{ broken").unwrap();
    assert!(desk.engine.tick(&desk.view).is_err() && desk.engine.turn(&id, false).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ broken");
}

#[test]
fn what_makes_no_sense_isnt_saved() {
    let mut desk = Desk::new();
    let good = desk.setup(When::Days { days: vec![1], hour: 9, minute: 0 });
    let zone = |timezone: &str| {
        let when = When::Days { days: vec![1], hour: 9, minute: 0 };
        Source::Schedule(Schedule { when, timezone: timezone.into() })
    };
    for wrong in [
        Setup { prompt: " ".into(), ..good.clone() },
        Setup { bot: String::new(), ..good.clone() },
        Setup { most_per_hour: 0, ..good.clone() },
        Setup { source: zone("Nowhere"), ..good.clone() },
        Setup { source: desk_every(1), ..good.clone() },
    ] {
        assert!(desk.engine.save(None, wrong).is_err());
    }
    assert!(desk.engine.triggers().unwrap().is_empty());
    desk.engine.save(None, good).unwrap();
}
