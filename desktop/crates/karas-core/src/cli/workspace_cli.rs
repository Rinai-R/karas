//! `Karas workspace …`: how agents create and arrange workspaces from their terminal.
//!
//! Definitions live in `workspace.json`, which the app reloads when it changes. Which workspace a
//! session is in is a label on its terminal, so it holds for as long as the session does.

use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde_json::json;

use crate::bots::memory::{domain_name, repository_of};
use crate::bots::workspace::{
    KarasBot, KarasProfileSession, KarasWorkspace, KarasWorkspaceFile, arrange_workspaces,
    load_workspace, partition_bot_panes, update_workspace,
};
use crate::cli::memory_cli::from_memory;
use crate::herdr::{AgentStart, HerdrClient, HerdrPane, HerdrSnapshot};
use crate::sessions::archive::{ask_to_put_away, bring_back};
use crate::system::config::karas_config_dir;
use crate::transcript::{TranscriptLoad, TranscriptStore};

pub(crate) const HELP: &str = "\
Create and arrange the workspaces in the Karas sidebar.

Usage: Karas workspace <command>

  list                              workspaces in order, each with its sessions (JSON)
  create <name> [--folder <dir>]    sessions running in <dir> belong to it by themselves
  rename <name> <new name>
  move <name> <position>            1 is first
  remove <name>                     its sessions keep running
  add <name> [<terminal>...]        put sessions in it; without any, the one this runs in
  take <terminal>...                take sessions out of the workspace they were put in
  run <name> [<task>]               start a session in it; - reads the task from stdin
      --agent <agent>               default: omp
      --folder <dir>                default: the workspace's
      --model <id>, --effort <level>
                                    default: as in the session this runs in, if the agent is the
                                    same, else the agent's own
      --domain <domain>             what the work is on, such as a repository. A bot's free worker
                                    that has the domain gets the task, else a new one, which has it
                                    from then on. A model or effort makes it a new one
      --new                         a new one in any case
  archived                          the workers that were put away, those of the bot this runs in or
                                    of all, with what each is about and said last (JSON)
  archive <terminal>                put a worker away: its agent is quit and its row goes. Not one
                                    that works, asks something or has a message waiting
  wake <id> [<task>]                have an archived worker go on where it was, in a new terminal,
                                    which this prints; - reads the task from stdin. Also wakes a
                                    session that sleeps, by its terminal, which it keeps

Karas archives workers by itself that were quiet for long. `run` never wakes one, but says so if one
had the domain. A worker that a bot starts is also told what the bot's memory has on the domain,
which is the folder's repository if none is given.

<terminal> is an address such as t7, as `list` prints it. Quote names with spaces.

`Karas app` lists what the window itself can be told, such as to show the terminal beside the
conversation. Only tell it something when the user asks for that.";

/// How a shell runs this program.
pub(crate) fn own_command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("'{}'", exe.to_string_lossy().replace('\'', "'\\''")))
}

/// Runs the command with the arguments after `workspace` and returns what it prints.
pub fn run(args: &[String]) -> Result<String> {
    let (command, args) = match args.split_first() {
        None => return Ok(HELP.to_string()),
        Some((command, args)) => (command.as_str(), args),
    };
    if matches!(command, "help" | "--help" | "-h") {
        return Ok(HELP.to_string());
    }
    let mut args = Args::parse(args)?;
    match command {
        "list" => {
            args.done()?;
            list(&current()?.1, &load_workspace()?.0)
        }
        "create" => {
            let name = args.name()?;
            let folder = args.folder.take().map(|f| absolute(&f)).transpose()?.unwrap_or_default();
            args.done()?;
            let (_, snapshot) = current()?;
            update_workspace(|wf| {
                if wf.workspaces.iter().any(|w| w.name == name) {
                    bail!("there already is a workspace {name:?}");
                }
                // One the sidebar shows for a folder keeps that folder.
                let shown = snapshot.workspaces.iter().find(|w| w.label == name);
                let path = match shown {
                    Some(shown) if folder.is_empty() => shown.folder.clone(),
                    _ => folder.clone(),
                };
                wf.workspaces.push(KarasWorkspace::new(&name, &path));
                Ok(())
            })?;
            Ok(format!("created {name:?}"))
        }
        "rename" => {
            let (name, new) = (args.name()?, args.name()?);
            args.done()?;
            let (client, snapshot) = current()?;
            let folder = find(&snapshot, &name)?;
            if snapshot.workspaces.iter().any(|w| w.label == new) {
                bail!("there already is a workspace {new:?}");
            }
            update_workspace(|wf| {
                match wf.workspaces.iter_mut().find(|w| w.name == name) {
                    Some(w) => w.name = new.clone(),
                    None => wf.workspaces.push(KarasWorkspace::new(&new, &folder)),
                }
                Ok(())
            })?;
            for pane in snapshot.panes.iter().filter(|p| p.workspace_label == name) {
                client.set_workspace(&pane.address, &new)?;
            }
            Ok(format!("renamed {name:?} to {new:?}"))
        }
        "move" => {
            let name = args.name()?;
            let position: usize = args
                .next()
                .context("where to? give a position, 1 is first")?
                .parse()
                .context("the position is a number, 1 is first")?;
            args.done()?;
            let (_, snapshot) = current()?;
            find(&snapshot, &name)?;
            update_workspace(|wf| {
                move_to(&mut wf.workspaces, &snapshot, &name, position);
                Ok(())
            })?;
            list(&current()?.1, &load_workspace()?.0)
        }
        "remove" => {
            let name = args.name()?;
            args.done()?;
            let (client, snapshot) = current()?;
            find(&snapshot, &name)?;
            let put: Vec<_> = snapshot.panes.iter().filter(|p| p.workspace_tag == name).collect();
            let (_, _, defined) = update_workspace(|wf| {
                let before = wf.workspaces.len();
                wf.workspaces.retain(|w| w.name != name);
                Ok(wf.workspaces.len() < before)
            })?;
            if !defined && put.is_empty() {
                bail!("{name:?} only shows the folder its sessions run in; it goes when they end");
            }
            for pane in put {
                client.set_workspace(&pane.address, "")?;
            }
            Ok(format!("removed {name:?}"))
        }
        "add" => {
            let name = args.name()?;
            let (client, snapshot) = current()?;
            find(&snapshot, &name)?;
            let mut terminals = args.rest();
            if terminals.is_empty() {
                terminals.push(own_terminal().context("which sessions? this doesn't run in one")?);
            }
            for terminal in &terminals {
                client.set_workspace(live(&snapshot, terminal)?, &name)?;
            }
            Ok(format!("{} in {name:?}", terminals.join(", ")))
        }
        "take" => {
            let terminals = args.rest();
            if terminals.is_empty() {
                bail!("which sessions?");
            }
            let (client, snapshot) = current()?;
            for terminal in &terminals {
                client.set_workspace(live(&snapshot, terminal)?, "")?;
            }
            Ok(format!("took out {}", terminals.join(", ")))
        }
        "run" => {
            let name = args.name()?;
            let (client, snapshot) = current()?;
            let mut cwd = find(&snapshot, &name)?;
            let folder_given = args.folder.is_some();
            if let Some(folder) = args.folder.take() {
                cwd = absolute(&folder)?;
            } else if cwd.is_empty() {
                cwd = absolute(".")?;
            }
            let mut start = AgentStart {
                cwd,
                agent: args.agent.take().unwrap_or_else(|| "omp".to_string()),
                model: args.model.take().unwrap_or_default(),
                effort: args.effort.take().unwrap_or_default(),
                workspace: name.clone(),
                task: args.rest().join(" "),
                domain: args.domain.take().map(|d| domain_name(&d)).transpose()?.unwrap_or_default(),
                ..Default::default()
            };
            if start.task == "-" {
                start.task = std::io::read_to_string(std::io::stdin())?;
            }
            let own = own_terminal();
            // A person at a shell isn't told what becomes of it.
            let caller = snapshot.panes.iter().find(|p| Some(&p.address) == own.as_ref() && p.has_agent());
            let mut others = String::new();
            // Held until it is dropped: of two tasks given at once, the second has to see that the
            // first keeps the worker busy.
            let _dispatch;
            if let Some(caller) = caller {
                let file = load_workspace()?.0;
                let bot = file.bot_itself_at(&caller.address).filter(|_| !start.task.is_empty());
                if let Some(bot) = bot {
                    let domain = match start.domain.as_str() {
                        "" => repository_of(Path::new(&start.cwd)).unwrap_or_default(),
                        domain => domain.to_string(),
                    };
                    let told = told_with(bot, &domain, caller);
                    if !start.domain.is_empty() {
                        let lock = std::fs::File::create(karas_config_dir().join("dispatch.lock"))?;
                        lock.lock()?;
                        _dispatch = lock;
                        let now = current()?.1;
                        let has_it = workers_on(&file, &now, &bot.id, &domain);
                        let chosen = !start.model.is_empty() || !start.effort.is_empty();
                        let fits = |p: &HerdrPane| start.agent.eq_ignore_ascii_case(p.display_agent());
                        let free = has_it.iter().find(|(pane, free)| *free && fits(pane));
                        if let Some((pane, _)) = free.filter(|_| !args.fresh && !chosen) {
                            let elsewhere = folder_given && bare(&pane.cwd) != bare(&start.cwd);
                            let place =
                                if elsewhere { format!("Work in {}.\n\n", start.cwd) } else { String::new() };
                            let text = format!("{place}{}{told}", start.task.trim());
                            client.send_from(&caller.address, &pane.address, &text)?;
                            return Ok(format!("gave it to {}, which has {domain}", pane.address));
                        }
                        let all: Vec<_> = has_it.iter().filter(|w| !w.1).map(|w| w.0.address.as_str()).collect();
                        if !all.is_empty() {
                            others = format!("; {} has {domain} too and is busy", all.join(", "));
                        }
                        let away = file.archived_of(&bot.id, &now.panes);
                        let had = away.iter().find(|s| had_domain(s).is_some_and(|d| d == domain));
                        if let Some(had) = had {
                            others += &format!(
                                "; {:?} had {domain} and is archived, `workspace wake {}` brings it back",
                                had.title, had.id
                            );
                        }
                    }
                    start.task += &told;
                }
                start_from(caller, &mut start)?;
            }
            let address = client.run_agent(&start)?.address;
            let or_default = |set: &str| if set.is_empty() { "default" } else { set }.to_string();
            let has = if start.domain.is_empty() { String::new() } else { format!(", has {}", start.domain) };
            Ok(format!(
                "started {address} in {name:?}: {}, model {}, effort {}{has}{others}",
                start.agent,
                or_default(&start.model),
                or_default(&start.effort)
            ))
        }
        "archived" => {
            args.done()?;
            let (_, snapshot) = current()?;
            let file = load_workspace()?.0;
            let own = own_terminal().and_then(|own| file.bot_itself_at(&own));
            archived(&snapshot, &file, own)
        }
        "archive" => {
            let terminal = args.next().context("which session?")?;
            args.done()?;
            let (_, snapshot) = current()?;
            let address = live(&snapshot, &terminal)?;
            ask_to_put_away(address)?;
            let file = load_workspace()?.0;
            let record = file.sessions.iter().find(|s| s.address == address && s.archived);
            let id = record.map(|s| format!(", `workspace wake {}` brings it back", s.id));
            Ok(format!("archived {address}{}", id.unwrap_or_default()))
        }
        "wake" => {
            let id = args.next().context("which one? `archived` lists them")?;
            let mut task = args.rest().join(" ");
            if task == "-" {
                task = std::io::read_to_string(std::io::stdin())?;
            }
            let (client, snapshot) = current()?;
            let file = load_workspace()?.0;
            let caller_at = own_terminal();
            if let Some(pane) = snapshot.panes.iter().find(|p| p.asleep && p.address == id) {
                // It knows whom to report to.
                match task.trim().is_empty() {
                    true => client.wake_session(&pane.address)?,
                    false => client.send_from(caller_at.as_deref().unwrap_or_default(), &pane.address, &task).map(|_| ())?,
                }
                return Ok(format!("{} goes on", pane.address));
            }
            let named = |s: &&KarasProfileSession| s.id == id || s.address == id;
            let record = file.sessions.iter().filter(|s| s.kept().is_some()).find(named);
            let record = record.with_context(|| format!("no archived session {id:?}; `archived` lists them"))?;
            let caller = snapshot.panes.iter().find(|p| Some(&p.address) == caller_at.as_ref() && p.has_agent());
            let bot = caller.and_then(|caller| Some((caller, file.bot_itself_at(&caller.address)?)));
            let parent = bot.map_or("", |(caller, _)| caller.address.as_str());
            let pane = bring_back(&client, &record.id, parent)?;
            let runs = format!("{:?} goes on in {}", record.title, pane.address);
            if task.trim().is_empty() {
                return Ok(runs);
            }
            if let Some((caller, bot)) = bot {
                task += &told_with(bot, &had_domain(record).unwrap_or_default(), caller);
            }
            let from = caller.map_or("", |caller| caller.address.as_str());
            let sent = client.send_from(from, &pane.address, &task);
            sent.with_context(|| format!("{runs}, but it wasn't told the task"))?;
            Ok(format!("{runs} and has the task"))
        }
        other => bail!("unknown command {other:?}\n\n{HELP}"),
    }
}

/// What a worker is told beside its task: what `bot` knows of the domain, and whom to report to.
fn told_with(bot: &KarasBot, domain: &str, caller: &HerdrPane) -> String {
    format!(
        "{}\n\nWhen you are done or stuck, report with `hc send {} '<result or blocker>'`: what you \
         did, what you checked and what is open.",
        from_memory(bot, domain),
        caller.address
    )
}

/// The domain an archived session looked after, as [`domain_of`] one that is there.
fn had_domain(session: &KarasProfileSession) -> Option<String> {
    let kept = session.kept()?;
    if kept.domain.is_empty() {
        return repository_of(Path::new(&kept.folder));
    }
    Some(kept.domain.clone())
}

fn archived(snapshot: &HerdrSnapshot, file: &KarasWorkspaceFile, own: Option<&KarasBot>) -> Result<String> {
    let bots = file.bots.iter().filter(|bot| own.is_none_or(|own| own.id == bot.id));
    let away = bots.flat_map(|bot| file.archived_of(&bot.id, &snapshot.panes).into_iter().map(move |s| (bot, s)));
    let (away, mut panes): (Vec<_>, Vec<_>) =
        away.filter_map(|(bot, s)| Some(((bot, s), s.stand_in()?))).unzip();
    TranscriptStore::default().mark_last_turns(&mut panes);
    let when = |ms| chrono::DateTime::from_timestamp_millis(ms).map(|at| at.to_rfc3339());
    let list: Vec<_> = away
        .iter()
        .zip(&panes)
        .map(|((bot, session), pane)| {
            json!({
                "id": session.id,
                "title": pane.conversation_title(),
                "bot": bot.name,
                "domain": had_domain(session),
                "workspace": session.workspace,
                "agent": session.agent,
                "folder": pane.cwd,
                "lastActive": when(pane.last_active_ms),
                "said": pane.say,
                "wasIn": session.address,
            })
        })
        .collect();
    Ok(serde_json::to_string_pretty(&list)?)
}

fn bare(folder: &str) -> &str {
    folder.trim_end_matches('/')
}

/// The domain a session looks after: the one it was given, else the repository it is in.
fn domain_of(pane: &HerdrPane) -> Option<String> {
    if pane.domain.is_empty() {
        return repository_of(Path::new(pane.local_folder()?));
    }
    Some(pane.domain.clone())
}

/// A bot's workers that look after `domain`, and whether each can take on something now. Those
/// that were given it come first, then the one that was at work last.
pub(crate) fn workers_on<'a>(
    file: &KarasWorkspaceFile,
    snapshot: &'a HerdrSnapshot,
    bot: &str,
    domain: &str,
) -> Vec<(&'a HerdrPane, bool)> {
    let owned = partition_bot_panes(file, &snapshot.panes).worker_panes_by_bot.remove(bot);
    let owned = owned.unwrap_or_default();
    let mut workers: Vec<_> = snapshot
        .panes
        .iter()
        .filter(|p| owned.contains(&p.id) && p.has_agent() && p.side_of.is_empty())
        .filter(|p| p.machine().is_none() && domain_of(p).is_some_and(|d| d == domain))
        // Where a trigger woke the bot, it leads itself.
        .filter(|p| file.bot_itself_at(&p.address).is_none())
        // One that hasn't said anything yet is only starting on what it was started for.
        .map(|p| (p, !p.is_working() && !p.needs_attention() && p.turns > 0))
        .collect();
    workers.sort_by_key(|(p, _)| (p.domain.is_empty(), std::cmp::Reverse(p.last_active_ms)));
    workers
}

/// The terminal this runs in.
pub(crate) fn own_terminal() -> Option<String> {
    std::env::var("HC_TERMINAL_ID").ok().filter(|id| !id.is_empty())
}

/// Has the session at work in `caller` start this one: it is its parent, Herdr shows both in the
/// same space, and what wasn't chosen for this one is as it is there.
fn start_from(caller: &HerdrPane, start: &mut AgentStart) -> Result<()> {
    start.parent = caller.address.clone();
    start.space = caller.space.clone();
    let chosen = !start.model.is_empty() && !start.effort.is_empty();
    if chosen || !start.agent.eq_ignore_ascii_case(caller.display_agent()) {
        return Ok(());
    }
    // It runs on this machine, as this does.
    let read = TranscriptStore::default().load(caller, 1, None, &|_, _| bail!("not on this machine"));
    let settings = match read {
        TranscriptLoad::Loaded(snapshot) => snapshot.settings,
        _ => Default::default(),
    };
    if start.model.is_empty() {
        ensure!(
            !settings.model.is_empty(),
            "can't tell which model this session uses; choose one with --model"
        );
        start.model = settings.model;
    }
    if start.effort.is_empty() {
        start.effort =
            if settings.effort_mode.is_empty() { settings.effort } else { settings.effort_mode };
    }
    Ok(())
}

#[derive(Default)]
struct Args {
    plain: std::collections::VecDeque<String>,
    folder: Option<String>,
    agent: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    domain: Option<String>,
    fresh: bool,
}

impl Args {
    fn parse(args: &[String]) -> Result<Self> {
        let mut parsed = Self::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let slot = match arg.as_str() {
                "--folder" => &mut parsed.folder,
                "--agent" => &mut parsed.agent,
                "--model" => &mut parsed.model,
                "--effort" => &mut parsed.effort,
                "--domain" => &mut parsed.domain,
                "--new" => {
                    parsed.fresh = true;
                    continue;
                }
                "--" => {
                    parsed.plain.extend(args.by_ref().cloned());
                    break;
                }
                flag if flag.starts_with("--") => bail!("unknown option {flag}\n\n{HELP}"),
                _ => {
                    parsed.plain.push_back(arg.clone());
                    continue;
                }
            };
            *slot = Some(args.next().with_context(|| format!("{arg} needs a value"))?.clone());
        }
        Ok(parsed)
    }

    fn next(&mut self) -> Option<String> {
        self.plain.pop_front()
    }

    fn name(&mut self) -> Result<String> {
        let name = self.next().map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
        name.context("a workspace name is missing")
    }

    fn rest(&mut self) -> Vec<String> {
        self.plain.drain(..).collect()
    }

    fn done(&self) -> Result<()> {
        if let Some(extra) = self.plain.front() {
            bail!("unexpected {extra:?}; quote names with spaces");
        }
        let options = [&self.folder, &self.agent, &self.model, &self.effort, &self.domain];
        if self.fresh || options.iter().any(|o| o.is_some()) {
            bail!("this command takes no such option\n\n{HELP}");
        }
        Ok(())
    }
}

/// What the sidebar shows right now.
pub(crate) fn current() -> Result<(HerdrClient, HerdrSnapshot)> {
    let client = HerdrClient::connect_default().context("herdr isn't running")?;
    let mut snapshot = client.fetch_snapshot()?;
    arrange_workspaces(&mut snapshot, &load_workspace()?.0.workspaces);
    Ok((client, snapshot))
}

/// The folder of a workspace the sidebar shows, empty if it has none.
fn find(snapshot: &HerdrSnapshot, name: &str) -> Result<String> {
    let found = snapshot.workspaces.iter().find(|w| w.label == name);
    let Some(found) = found else {
        let names: Vec<&str> = snapshot.workspaces.iter().map(|w| w.label.as_str()).collect();
        bail!("no workspace {name:?}; there are: {}", names.join(", "));
    };
    Ok(found.folder.clone())
}

pub(crate) fn live<'a>(snapshot: &'a HerdrSnapshot, terminal: &str) -> Result<&'a str> {
    let pane = snapshot.panes.iter().find(|p| p.address == terminal || p.id == terminal);
    pane.map(|p| p.address.as_str()).with_context(|| format!("no running session {terminal:?}"))
}

fn absolute(folder: &str) -> Result<String> {
    let path = std::fs::canonicalize(Path::new(folder))
        .with_context(|| format!("no folder {folder:?}"))?;
    if !path.is_dir() {
        bail!("{folder:?} is not a folder");
    }
    Ok(path.to_string_lossy().into_owned())
}

fn list(snapshot: &HerdrSnapshot, file: &KarasWorkspaceFile) -> Result<String> {
    let owned = partition_bot_panes(file, &snapshot.panes);
    let bot_of = |pane: &HerdrPane| {
        let home = |id: &str| owned.home_pane_by_bot.get(id) == Some(&pane.id);
        let works = |id: &str| owned.worker_panes_by_bot.get(id).is_some_and(|w| w.contains(&pane.id));
        file.bots.iter().find(|b| home(&b.id) || works(&b.id)).map(|b| b.name.as_str())
    };
    let workspaces: Vec<_> = snapshot
        .workspaces
        .iter()
        .map(|w| {
            let sessions: Vec<_> = snapshot
                .panes
                .iter()
                .filter(|p| p.workspace_label == w.label)
                .map(|p| {
                    json!({
                        "terminal": p.address,
                        "title": p.conversation_title(),
                        "agent": p.display_agent(),
                        "status": p.status,
                        "folder": p.cwd,
                        "bot": bot_of(p),
                        "domain": domain_of(p),
                    })
                })
                .collect();
            json!({ "name": w.label, "folder": w.folder, "sessions": sessions })
        })
        .collect();
    Ok(serde_json::to_string_pretty(&workspaces)?)
}

/// Moves a workspace to `position`. Those the sidebar only shows for a folder come after the
/// defined ones, so the ones that are to stay before it get defined as well.
fn move_to(
    defined: &mut Vec<KarasWorkspace>,
    snapshot: &HerdrSnapshot,
    name: &str,
    position: usize,
) {
    let mut order: Vec<KarasWorkspace> = snapshot
        .workspaces
        .iter()
        .map(|shown| {
            let known = defined.iter().find(|w| w.name == shown.label);
            known.cloned().unwrap_or_else(|| KarasWorkspace::new(&shown.label, &shown.folder))
        })
        .collect();
    let Some(from) = order.iter().position(|w| w.name == name) else {
        return;
    };
    let moved = order.remove(from);
    let to = position.saturating_sub(1).min(order.len());
    order.insert(to, moved);
    let last_defined = order.iter().rposition(|w| defined.iter().any(|d| d.name == w.name));
    order.truncate(last_defined.unwrap_or(0).max(to) + 1);
    *defined = order;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::herdr::{HerdrPane, HerdrWorkspace};

    #[test]
    fn moving_defines_only_the_folders_it_has_to_pass() {
        let shown = |label: &str| HerdrWorkspace {
            label: label.into(),
            folder: format!("/{label}"),
            ..Default::default()
        };
        let snapshot = HerdrSnapshot {
            workspaces: ["a", "b", "c", "d"].map(shown).to_vec(),
            ..Default::default()
        };
        let names = |defined: &[KarasWorkspace]| -> Vec<String> {
            defined.iter().map(|w| w.name.clone()).collect()
        };

        let mut defined = vec![KarasWorkspace::new("a", "")];
        move_to(&mut defined, &snapshot, "c", 1);
        assert_eq!(names(&defined), ["c", "a"]);
        assert_eq!((defined[0].path.as_str(), defined[1].path.as_str()), ("/c", ""));

        let mut defined = vec![KarasWorkspace::new("a", "")];
        move_to(&mut defined, &snapshot, "a", 3);
        assert_eq!(names(&defined), ["b", "c", "a"]);

        let mut defined = vec![KarasWorkspace::new("a", "")];
        move_to(&mut defined, &snapshot, "a", 99);
        assert_eq!(names(&defined), ["b", "c", "d", "a"]);
    }

    #[test]
    fn sessions_go_by_label_then_folder_then_where_herdr_has_them() {
        let pane = |address: &str, tag: &str, cwd: &str| HerdrPane {
            address: address.into(),
            workspace_tag: tag.into(),
            workspace_label: "derived".into(),
            cwd: cwd.into(),
            ..Default::default()
        };
        let mut snapshot = HerdrSnapshot {
            panes: vec![
                pane("t1", "", "/other"),
                pane("t2", "", "/work"),
                pane("t3", "Research", "/work"),
                pane("t4", "Loose", "/loose"),
            ],
            ..Default::default()
        };
        let defined = [KarasWorkspace::new("Research", ""), KarasWorkspace::new("Work", "/work/")];
        arrange_workspaces(&mut snapshot, &defined);
        let of: Vec<_> = snapshot.panes.iter().map(|p| p.workspace_label.as_str()).collect();
        assert_eq!(of, ["derived", "Work", "Research", "Loose"]);
        let shown: Vec<_> = snapshot.workspaces.iter().map(|w| w.label.as_str()).collect();
        assert_eq!(shown, ["Research", "Work", "derived", "Loose"]);
    }
}
