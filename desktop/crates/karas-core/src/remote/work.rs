//! Handing out work through the Karas of another computer: what it answers to `work.…`, and that
//! computer as [`crate::work`] sees it.
//!
//! Commands such as `Karas workspace run` are processes of their own, but only one Karas at a time is
//! connected to the others. So all of this goes through a socket of that one, in the folder of the
//! pairings, which only the user can open.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Weak;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::net::UnixListener;

use super::computers::{AWAY, Computers, Inner, Refused, Told, read_records};
use crate::herdr::HerdrPane;
use crate::herdr::computer::HerdrComputer;
use crate::system::i18n::Trouble;
use crate::work::{Computer, Failure, LARGEST, Line, Off, Order, Output, RUN_LIMIT, Session, Why, address};

const SOCKET: &str = "work.sock";
/// What everything that only a computer with [`super::phones::Power::Jobs`] may ask begins with.
pub(super) const WORK: &str = "work.";
/// How long the other Karas has to answer. Starting an agent may take a while.
const LIMIT: Duration = Duration::from_secs(100);

/// Does what the computer called `by` asks for, on this one.
pub(super) fn serve(
    here: &HerdrComputer,
    by: &str,
    method: &str,
    params: &Value,
    input: &[u8],
) -> Result<(Value, Vec<u8>), Failure> {
    let text = |name: &str| {
        let text = params[name].as_str().with_context(|| format!("{name} is missing"));
        text.map_err(Failure::No)
    };
    let plain = |value: Value| Ok((value, Vec::new()));
    match method.strip_prefix(WORK).unwrap_or_default() {
        "sessions" => plain(json!(here.sessions().map_err(Failure::No)?)),
        "start" => {
            let order = serde_json::from_value::<Order>(params["order"].clone());
            let mut order = order.map_err(|err| Failure::No(err.into()))?;
            order.folder = here.folder(&order).map_err(Failure::No)?;
            // That one is a session over there.
            order.boss.clear();
            plain(json!(here.start(&order)?))
        }
        "tell" => {
            let from = match text("from")? {
                "" => String::new(),
                from => address(by, from),
            };
            here.tell(text("session")?, &from, text("text")?)?;
            plain(Value::Null)
        }
        "said" => plain(json!(here.said(text("session")?).map_err(Failure::No)?)),
        "said_before" => plain(json!(here.said_before(text("session")?).map_err(Failure::No)?)),
        "run" => {
            let argv = serde_json::from_value::<Vec<String>>(params["argv"].clone());
            let argv = argv.map_err(|err| Failure::No(err.into()))?;
            let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
            let ran = here.run(text("folder")?, &argv, input)?;
            let what = json!({ "code": ran.code, "cut": ran.cut, "late": ran.late, "out": ran.out.len() });
            Ok((what, [ran.out, ran.err].concat()))
        }
        other => Err(Failure::No(anyhow!("this Karas can't do {other:?}, it may have to be updated"))),
    }
}

/// A computer, as the Karas that is connected to it tells other processes.
#[derive(Serialize, Deserialize)]
struct Known {
    id: String,
    name: String,
    line: Line,
    sessions: Vec<Told>,
}

#[derive(Serialize, Deserialize)]
struct Ask {
    /// Empty to hear which there are.
    #[serde(default)]
    computer: String,
    #[serde(default)]
    method: String,
    #[serde(default)]
    params: Value,
    /// How many bytes follow.
    #[serde(default)]
    input: usize,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Answer {
    /// And how many bytes follow.
    Done(Value, usize),
    No(String),
    Unsure(String),
}

/// Lets other processes of the user work with the computers, for as long as there is `inner`.
pub(super) fn open(dir: &Path, inner: Weak<Inner>) -> Result<()> {
    let path = dir.join(SOCKET);
    // Whoever had the lock before left it.
    let _ = std::fs::remove_file(&path);
    std::fs::set_permissions(dir, PermissionsExt::from_mode(0o700))?;
    let listener = UnixListener::bind(&path).with_context(|| format!("no socket at {}", path.display()))?;
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let inner = inner.clone();
            tokio::task::spawn_blocking(move || {
                let stream = stream.into_std().and_then(|stream| stream.set_nonblocking(false).map(|()| stream));
                if let Err(err) = stream.map_err(Into::into).and_then(|stream| hear(&inner, &stream)) {
                    log::warn!("a process that asked for another computer isn't answered: {err:#}");
                }
            });
        }
    });
    Ok(())
}

fn hear(inner: &Weak<Inner>, stream: &UnixStream) -> Result<()> {
    let (ask, input) = read::<Ask>(stream, |ask| ask.input)?;
    let computers = Computers(inner.upgrade().context("Karas is closing")?);
    if ask.computer.is_empty() {
        let all: Vec<Known> = computers.list().into_iter().filter_map(known).collect();
        return write(stream, &Answer::Done(json!(all), 0), &[]);
    }
    ensure!(ask.method.starts_with(WORK), "{} isn't work", ask.method);
    let mut params = ask.params;
    params["input"] = json!(input.len());
    let limit = if ask.method == "work.run" { RUN_LIMIT + LIMIT } else { LIMIT };
    match computers.exchange(&ask.computer, &ask.method, &params, &input, limit) {
        Ok((value, bytes)) => write(stream, &Answer::Done(value, bytes.len()), &bytes),
        Err(err) => {
            let is_certain = match err.downcast_ref::<Refused>() {
                Some(refused) => !refused.unsure,
                None => err.downcast_ref::<Trouble>() == Some(&AWAY),
            };
            let (no, unsure): (fn(_) -> _, fn(_) -> _) = (Answer::No, Answer::Unsure);
            write(stream, &(if is_certain { no } else { unsure })(format!("{err:#}")), &[])
        }
    }
}

fn known(computer: super::computers::Computer) -> Option<Known> {
    // It has no name until it was connected once.
    (!computer.name.is_empty()).then(|| Known {
        line: computer.line(),
        sessions: computer.home.sessions.clone(),
        id: computer.id,
        name: computer.name,
    })
}

/// A line of JSON, and then as many bytes as that says.
fn read<T: serde::de::DeserializeOwned>(stream: &UnixStream, bytes: impl Fn(&T) -> usize) -> Result<(T, Vec<u8>)> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    ensure!(reader.read_line(&mut line)? > 0, "it hung up");
    let told = serde_json::from_str(&line)?;
    let count = bytes(&told);
    ensure!(count <= 2 * LARGEST, "that is too much");
    let mut all = vec![0; count];
    reader.read_exact(&mut all)?;
    Ok((told, all))
}

fn write(mut stream: &UnixStream, told: &impl Serialize, bytes: &[u8]) -> Result<()> {
    let mut line = serde_json::to_vec(told)?;
    line.push(b'\n');
    stream.write_all(&line)?;
    Ok(stream.write_all(bytes)?)
}

/// A computer this one may hand out work to through the Karas there.
pub struct KarasComputer {
    dir: PathBuf,
    id: String,
    name: String,
}

/// Those whose pairings are in `dir`.
pub fn paired(dir: &Path) -> Result<Vec<KarasComputer>> {
    let of = |known: Known| KarasComputer { dir: dir.to_path_buf(), id: known.id, name: known.name };
    Ok(all_known(dir)?.into_iter().map(of).collect())
}

/// Their sessions, as the sidebar shows them.
pub fn panes(dir: &Path) -> Result<Vec<HerdrPane>> {
    let mut panes = Vec::new();
    for known in all_known(dir)? {
        let cut_off = match known.line {
            Line::Off(off) => Some(off),
            Line::Connected | Line::Connecting => None,
        };
        let pane = |told: &Told| HerdrPane { cut_off: cut_off.clone(), ..told.pane(&known.name) };
        panes.extend(known.sessions.iter().map(pane));
    }
    Ok(panes)
}

fn all_known(dir: &Path) -> Result<Vec<Known>> {
    let records = read_records(dir);
    if records.is_empty() {
        return Ok(Vec::new());
    }
    match ask(dir, &Ask { computer: String::new(), method: String::new(), params: Value::Null, input: 0 }, &[]) {
        Ok((all, _)) => Ok(serde_json::from_value(all)?),
        Err(Failure::No(_)) => {
            let now_ms = chrono::Utc::now().timestamp_millis();
            let off = || Line::Off(Off { since_ms: now_ms, why: Why::Lost("Karas isn't open on this computer".into()) });
            let of = |(id, name)| Known { id, name, line: off(), sessions: Vec::new() };
            Ok(records.iter().map(|record| record.who()).filter(|(_, name)| !name.is_empty()).map(of).collect())
        }
        Err(Failure::Unsure(err)) => Err(err),
    }
}

fn ask(dir: &Path, ask: &Ask, input: &[u8]) -> Result<(Value, Vec<u8>), Failure> {
    let stream = UnixStream::connect(dir.join(SOCKET));
    let stream = stream.map_err(|_| Failure::No(anyhow!("Karas has to be open on this computer for that")))?;
    let asked = || -> Result<(Answer, Vec<u8>)> {
        write(&stream, ask, input)?;
        read::<Answer>(&stream, |answer| if let Answer::Done(_, bytes) = answer { *bytes } else { 0 })
    };
    match asked().context("Karas was closed before it had the answer").map_err(Failure::Unsure)? {
        (Answer::Done(value, _), bytes) => Ok((value, bytes)),
        (Answer::No(why), _) => Err(Failure::No(anyhow!(why))),
        (Answer::Unsure(why), _) => Err(Failure::Unsure(anyhow!(why))),
    }
}

impl KarasComputer {
    fn ask(&self, what: &str, params: Value, input: &[u8]) -> Result<(Value, Vec<u8>), Failure> {
        let (computer, method) = (self.id.clone(), format!("{WORK}{what}"));
        ask(&self.dir, &Ask { computer, method, params, input: input.len() }, input)
    }

    fn words(&self, what: &str, session: &str) -> Result<String> {
        let said = self.ask(what, json!({ "session": session }), &[]).map_err(Failure::into_inner)?.0;
        Ok(said.as_str().context("it gave no words")?.to_string())
    }
}

impl Computer for KarasComputer {
    fn id(&self) -> &str {
        &self.id
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn line(&self) -> Line {
        let known = all_known(&self.dir).unwrap_or_default().into_iter().find(|known| known.id == self.id);
        known.map_or(Line::Connecting, |known| known.line)
    }

    fn sessions(&self) -> Result<Vec<Session>> {
        Ok(serde_json::from_value(self.ask("sessions", json!({}), &[]).map_err(Failure::into_inner)?.0)?)
    }

    fn start(&self, order: &Order) -> Result<String, Failure> {
        let started = self.ask("start", json!({ "order": order }), &[])?.0;
        let id = started.as_str().map(str::to_string);
        id.ok_or_else(|| Failure::Unsure(anyhow!("it was started, but {} didn't say as what", self.name)))
    }

    fn tell(&self, session: &str, from: &str, text: &str) -> Result<(), Failure> {
        self.ask("tell", json!({ "session": session, "from": from, "text": text }), &[])?;
        Ok(())
    }

    fn said(&self, session: &str) -> Result<String> {
        self.words("said", session)
    }

    fn said_before(&self, session: &str) -> Result<String> {
        self.words("said_before", session)
    }

    fn run(&self, folder: &str, argv: &[&str], input: &[u8]) -> Result<Output, Failure> {
        let (what, mut out) = self.ask("run", json!({ "folder": folder, "argv": argv }), input)?;
        let split = what["out"].as_u64().map_or(out.len(), |out| out as usize).min(out.len());
        let err = out.split_off(split);
        let code = what["code"].as_i64().map(|code| code as i32);
        Ok(Output { code, out, err, cut: what["cut"] == true, late: what["late"] == true })
    }
}
