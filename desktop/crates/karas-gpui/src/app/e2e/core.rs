//! A herdr-core that speaks the real protocol over a real socket but runs nothing. Its agents
//! write omp transcripts where omp does; the test says what they answer.

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use karas_core::herdr::{
    FRAME_AUTOMATIC_INPUT, FRAME_CLOSE, FRAME_DATA, FRAME_FOCUS, FRAME_RESIZE, decode_frames, encode_frame,
};
use parking_lot::Mutex;
use serde_json::{Value, json};

const CHANNEL: u32 = 1;
/// How big a terminal is that nobody types in.
const HEADLESS: (u16, u16) = (200, 120);

#[derive(Default)]
struct State {
    home: PathBuf,
    terminals: Vec<Value>,
    docs: HashMap<String, (Value, u64)>,
    /// Every request that changes something, in order.
    calls: Vec<(String, Value)>,
    /// What to answer a method with instead, once.
    failures: HashMap<String, String>,
    /// The next call of this gets no answer: the connection breaks.
    unanswered: Option<String>,
    /// The core is gone once it has pasted the next message, or also pressed Enter.
    gone_after: Option<bool>,
    /// Calls of this wait until it is let go.
    held: Option<String>,
    /// The next message stays in the input of the agent it is for.
    deaf: bool,
    /// What was told to agents that take it when a test says so.
    late: Option<Vec<(String, String)>>,
    /// ctrl+c doesn't clear an input.
    keeps_input: bool,
    /// Files are really put, and omp has the pictures it was given in its transcript.
    keeps_files: bool,
    screens: HashMap<String, Screen>,
    /// How often the screen of each terminal was read.
    reads: HashMap<String, usize>,
    records: u64,
    /// The last record of each transcript, which the next one follows.
    last_records: HashMap<PathBuf, String>,
    /// How many events there were, and who hears them.
    seq: u64,
    subscribers: Vec<UnixStream>,
}

impl State {
    fn tell(&mut self, kind: &str, address: Option<&str>, data: Value) {
        self.seq += 1;
        let params = json!({ "seq": self.seq, "type": kind, "terminal": address, "data": data });
        let line = json!({ "jsonrpc": "2.0", "method": "event", "params": params });
        self.subscribers.retain_mut(|to| writeln!(to, "{line}").is_ok());
    }
}

#[derive(Default)]
struct Screen {
    size: (u16, u16),
    resized_at: Option<Instant>,
    /// Everything the program printed.
    output: Vec<u8>,
    /// What the core shows of that at another size, followed by the new width.
    reflowed: Option<Vec<u8>>,
    typed: Vec<u8>,
    /// What came in without counting as typed.
    pasted: Vec<u8>,
    /// What is in the agent's input, which goes with the next message.
    input: Vec<u8>,
    focused: bool,
    viewers: Vec<UnixStream>,
    /// The size of each viewer that types, the last active one last. The terminal has that one's.
    typists: Vec<(u64, (u16, u16))>,
    /// How often a viewer has come for the size, other than the other window.
    claims: usize,
    /// The other window gets the size back at once.
    kept: bool,
    /// How long the core takes to hear of a new size.
    resize_takes: Duration,
    /// How many new sizes have come in, also those it still takes its time over.
    resizes_heard: usize,
    /// What the first paint has at its end, as from a core that sends pictures again.
    replayed: Vec<u8>,
}

impl Screen {
    fn show(&mut self, frame: u8, payload: &[u8]) {
        let bytes = encode_frame(CHANNEL, frame, payload);
        self.viewers.retain_mut(|viewer| viewer.write_all(&bytes).is_ok());
    }

    /// The viewer types, comes to the terminal or changes its size, so its size counts.
    fn touch(&mut self, viewer: u64, size: Option<(u16, u16)>) {
        let before = self.typists.iter().position(|(id, _)| *id == viewer);
        let before = before.map(|at| self.typists.remove(at).1);
        self.typists.extend(size.or(before).map(|size| (viewer, size)));
        self.claims += usize::from(viewer != 0);
        if self.kept {
            self.typists.sort_by_key(|(id, _)| *id == 0);
        }
        self.follow();
    }

    fn follow(&mut self) {
        let new = self.typists.last().map_or(HEADLESS, |(_, size)| *size);
        if new == self.size {
            return;
        }
        self.size = new;
        self.resized_at = Some(Instant::now());
        self.show(FRAME_RESIZE, &size(new.0, new.1));
        let mut repaint = b"\x18\x1b[!p\x1b[2J\x1b[3J\x1b[H".to_vec();
        match &self.reflowed {
            Some(shown) => {
                repaint.extend_from_slice(shown);
                repaint.extend_from_slice(new.0.to_string().as_bytes());
            }
            None => repaint.extend(without_pictures(&self.output)),
        }
        self.show(FRAME_DATA, &repaint);
    }
}

/// What the core paints of an output: the cells of a picture, but not the picture.
fn without_pictures(mut output: &[u8]) -> Vec<u8> {
    let mut paint = Vec::new();
    let find = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).position(|part| part == needle);
    while let Some(start) = find(output, b"\x1b_G") {
        paint.extend_from_slice(&output[..start]);
        let end = find(&output[start..], b"\x1b\\").expect("the picture's end");
        output = &output[start + end + 2..];
    }
    paint.extend_from_slice(output);
    paint
}

/// What the agent that `run` started is told besides its task, also if that is in a file.
pub fn note_of(run: &Value) -> String {
    let argv = run["argv"].as_array().unwrap();
    let at = argv.iter().position(|arg| arg == "--append-system-prompt").expect("it is told something");
    let note = argv[at + 1].as_str().unwrap();
    fs::read_to_string(note).unwrap_or_else(|_| note.to_string())
}

#[derive(Clone)]
pub struct FakeCore(Arc<Mutex<State>>);

impl FakeCore {
    pub fn listen(socket: &Path, home: &Path) -> Self {
        let listener = UnixListener::bind(socket).expect("bind the fake core's socket");
        let core = Self(Arc::new(Mutex::new(State {
            home: home.to_path_buf(),
            ..Default::default()
        })));
        let serving = core.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let core = serving.clone();
                std::thread::spawn(move || core.serve(stream));
            }
        });
        core
    }

    /// A session someone started in a terminal of their own, in the folder `folder` of the home.
    pub fn add_session(&self, agent: &str, folder: &str) -> String {
        let cwd = self.0.lock().home.join(folder);
        fs::create_dir_all(&cwd).unwrap();
        self.start(&json!({ "argv": [agent], "cwd": cwd }))
    }

    /// A session that the one at `parent` started with `hc run`.
    pub fn add_child(&self, parent: &str, agent: &str, folder: &str) -> String {
        let cwd = self.0.lock().home.join(folder);
        fs::create_dir_all(&cwd).unwrap();
        self.start(&json!({ "argv": [agent], "cwd": cwd, "parent": parent }))
    }

    /// A session on another machine called `box`, whose home is the folder `box` of this one.
    pub fn add_far_session(&self, agent: &str, folder: &str) -> String {
        let cwd = self.0.lock().home.join("box").join(folder);
        fs::create_dir_all(&cwd).unwrap();
        self.start(&json!({ "argv": [agent], "cwd": cwd, "on": "box" }))
    }

    fn start(&self, params: &Value) -> String {
        let mut state = self.0.lock();
        let number = state.terminals.len() + 1;
        let address = match params["on"].as_str() {
            Some(machine) => format!("{machine}/t{number}"),
            None => format!("t{number}"),
        };
        let argv: Vec<&str> =
            params["argv"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let agent = argv.first().copied().unwrap_or("");
        let now = chrono::Utc::now().timestamp_millis();
        state.terminals.push(json!({
            "address": address,
            "argv": argv,
            "agent": agent,
            "cwd": params["cwd"],
            "labels": params.get("labels").cloned().unwrap_or(json!({})),
            "parent": params["parent"],
            "state": "live",
            "status": { "state": "idle" },
            "turn": 0,
            "created_ms": now,
            "status_ms": now,
        }));
        state.screens.insert(address.clone(), Screen { size: (80, 24), ..Default::default() });
        let record = state.terminals[state.terminals.len() - 1].clone();
        state.tell("created", Some(&address), record);
        // The first message is what neither is an option nor its value.
        let (mut words, mut task) = (argv.iter().skip(1), None);
        while let Some(word) = words.next() {
            if *word == "--auto-approve" {
                // It has no value.
            } else if word.starts_with('-') {
                words.next();
            } else {
                task = Some(word.trim().to_string());
            }
        }
        drop(state);
        let late = task.as_ref().filter(|_| self.0.lock().late.is_some());
        if let Some(task) = late {
            self.0.lock().late.as_mut().unwrap().push((address.clone(), task.clone()));
        } else if let Some(task) = task {
            self.told(&address, &task);
        }
        address
    }

    /// The agent got a message and works on it.
    fn told(&self, address: &str, text: &str) {
        let (before, pictures) = self.take_input(address);
        if before.starts_with('/') || text.starts_with('/') {
            return;
        }
        let mut content = vec![json!({ "type": "text", "text": format!("{before}{text}") })];
        content.extend(pictures);
        self.record(address, json!({ "role": "user", "content": content }));
        // Some agents never say what they do.
        if !self.terminal(address)["status"].is_null() {
            self.set(address, "status", json!({ "state": "working" }));
        }
    }

    /// A paste into the input of an agent. omp asks what to do with one of 100 lines and more, and the
    /// Enter after it picks what it offers first. One over 2000 lines it saves. Gives whether an Enter
    /// still submits it.
    fn paste(&self, address: &str, text: &str) -> bool {
        let is_omp = self.terminal(address)["agent"] == "omp";
        let mut state = self.0.lock();
        let input = &mut state.screens.get_mut(address).unwrap().input;
        let (pasted, submits) = match text.split('\n').count() {
            lines if is_omp && lines > 2000 => ("local://paste-1.md ".to_string(), true),
            lines if is_omp && lines >= 100 => (format!("<attachment>\n{text}\n</attachment> "), false),
            // It is folded, and a space follows it.
            lines if is_omp && (lines > 10 || text.encode_utf16().count() > 1000) => (format!("{text} "), true),
            _ => (text.to_string(), true),
        };
        input.extend(format!("\x1b[200~{pasted}\x1b[201~").bytes());
        submits
    }

    /// What was pasted and isn't a picture, which goes with the message that is sent next.
    fn words_ahead(&self, address: &str) -> String {
        let state = self.0.lock();
        let input = String::from_utf8_lossy(&state.screens[address].input).into_owned();
        let pasted = input.split("\x1b[200~").skip(1).filter_map(|part| part.split("\x1b[201~").next());
        pasted.filter(|part| !(part.starts_with('\'') && part.ends_with('\''))).collect()
    }

    /// What is in the input, as it is seen.
    pub fn in_input(&self, address: &str) -> String {
        let input = String::from_utf8_lossy(&self.0.lock().screens[address].input).into_owned();
        let parts = input.split("\x1b[200~").flat_map(|part| part.split("\x1b[201~"));
        parts.map(|part| if part.starts_with("'/") { "🖼#1 " } else { part }).collect()
    }

    /// What was in the input before a message, as omp writes it down: words, and pictures of which
    /// only a space is left in the text.
    fn take_input(&self, address: &str) -> (String, Vec<Value>) {
        let mut state = self.0.lock();
        let keeps_files = state.keeps_files;
        let input = state.screens.get_mut(address).map(|screen| std::mem::take(&mut screen.input));
        let input = String::from_utf8(input.unwrap_or_default()).unwrap();
        let (mut words, mut pictures) = (String::new(), Vec::new());
        for part in input.split("\x1b[200~").flat_map(|part| part.split("\x1b[201~")) {
            let file = part.strip_prefix('\'').and_then(|part| part.strip_suffix('\''));
            match file.and_then(|file| fs::read(file).ok()) {
                Some(bytes) => {
                    let kind = if bytes.starts_with(b"\x89PNG") { "image/png" } else { "image/jpeg" };
                    pictures.push(json!({ "type": "image", "mimeType": kind, "data": BASE64.encode(bytes) }));
                    words.push(' ');
                }
                None if file.is_some() && !keeps_files => {}
                None => words += part,
            }
        }
        (words, pictures)
    }

    pub fn keep_files(&self) {
        self.0.lock().keeps_files = true;
    }

    /// Nothing but [`Self::empty_input`] clears an input from now on.
    pub fn keep_input(&self) {
        self.0.lock().keeps_input = true;
    }

    /// Someone clears it in the terminal.
    pub fn empty_input(&self, address: &str) {
        self.0.lock().screens.get_mut(address).unwrap().input.clear();
    }

    /// Something was typed in the terminal and not sent.
    pub fn leave_in_input(&self, address: &str, words: &str) {
        self.0.lock().screens.get_mut(address).unwrap().input.extend_from_slice(words.as_bytes());
    }

    /// The agent answers and is done.
    pub fn reply(&self, address: &str, text: &str) {
        self.say(address, text);
        self.set(address, "status", json!({ "state": "done" }));
    }

    /// The agent says something and goes on.
    pub fn say(&self, address: &str, text: &str) {
        self.record(address, json!({
            "role": "assistant",
            "model": "fake/large",
            "content": [{ "type": "text", "text": text }],
            "usage": { "input": 1200, "output": 300, "contextWindow": 200000 },
        }));
    }

    /// Appends a message to the session's transcript.
    pub fn record(&self, address: &str, message: Value) {
        self.append(address, json!({ "type": "message", "message": message }));
    }

    pub fn append(&self, address: &str, mut record: Value) {
        let file = self.transcript(address);
        let mut state = self.0.lock();
        state.records += 1;
        let id = format!("r{}", state.records);
        record["id"] = json!(id);
        record["parentId"] = json!(state.last_records.insert(file.clone(), id));
        if record["timestamp"].is_null() {
            record["timestamp"] = json!(chrono::Utc::now().to_rfc3339());
        }
        let mut out = fs::OpenOptions::new().create(true).append(true).open(file).unwrap();
        writeln!(out, "{record}").unwrap();
    }

    /// A subagent of the session calls a tool.
    pub fn agent_does(&self, address: &str, name: &str, call: Value) {
        let folder = self.transcript(address).with_extension("");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join(format!("{name}.jsonl"));
        let message = json!({ "role": "assistant", "content": [call] });
        let record = json!({ "type": "message", "id": message["content"][0]["id"], "message": message });
        let mut out = fs::OpenOptions::new().create(true).append(true).open(file).unwrap();
        writeln!(out, "{record}").unwrap();
    }

    pub fn transcript(&self, address: &str) -> PathBuf {
        let cwd = PathBuf::from(self.terminal(address)["cwd"].as_str().unwrap_or(""));
        let mut home = self.0.lock().home.clone();
        if let Some((machine, _)) = address.split_once('/') {
            home.push(machine);
        }
        let resumed = self.resumed(address);
        let name = cwd.strip_prefix(&home).unwrap().to_string_lossy().replace('/', "-");
        let folder = home.join(".omp/agent/sessions").join(format!("-{name}"));
        fs::create_dir_all(&folder).unwrap();
        let own = || format!("session_{}", address.replace('/', "-"));
        let file = folder.join(format!("{}.jsonl", resumed.unwrap_or_else(own)));
        if !file.exists() {
            let head = json!({ "type": "session", "version": 3, "id": address, "cwd": cwd });
            fs::write(&file, format!("{head}\n")).unwrap();
            let id = file.file_stem().unwrap().to_string_lossy().into_owned();
            self.set(address, "session_id", json!(id));
        }
        file
    }

    pub fn terminal(&self, address: &str) -> Value {
        let state = self.0.lock();
        state.terminals.iter().find(|t| t["address"] == address).cloned().unwrap_or(Value::Null)
    }

    pub fn set(&self, address: &str, key: &str, value: Value) {
        let mut state = self.0.lock();
        let Some(t) = state.terminals.iter_mut().find(|t| t["address"] == address) else { return };
        let turn = t["turn"].clone();
        if key == "status" {
            // A turn is over when it stops working.
            if t["status"]["state"] == "working" && value["state"] != "working" {
                t["turn"] = json!(t["turn"].as_u64().unwrap() + 1);
            }
            if t["status"]["state"] != value["state"] {
                t["status_ms"] = json!(chrono::Utc::now().timestamp_millis());
            }
        }
        t[key] = value;
        let now = t.clone();
        if now["turn"] != turn {
            state.tell("turn", Some(address), json!({ "turn": now["turn"] }));
        }
        match key {
            "turn" => {}
            "status" => state.tell(key, Some(address), json!({
                "status": now["status"],
                "records": {},
                "reported": true,
                "status_ms": now["status_ms"],
            })),
            "title" | "labels" => state.tell(key, Some(address), json!({ key: now[key] })),
            "state" => state.tell("finished", Some(address), json!({
                "reason": now["reason"],
                "exit_code": now["exit_code"],
            })),
            // Told together with the end, or not at all.
            "reason" | "exit_code" | "screen" => {}
            _ => state.tell("restarted", Some(address), now),
        }
    }

    /// Its agent is quit and its shell rests, as Alma does to sessions that are idle for long. A
    /// key brings the shell back.
    pub fn put_to_sleep(&self, address: &str) {
        let id = self.terminal(address)["session_id"].as_str().expect("it has a session").to_string();
        self.set(address, "agent", json!("zsh"));
        self.set(address, "argv", json!(["/bin/zsh"]));
        self.set(address, "labels", json!({ "alma.session": format!("omp:id:{id}") }));
        let rest = ["/bin/sh", "/shared/alma-rest.sh", "/bin/zsh", "-l"];
        self.set(address, "foreground", json!({ "name": "sh", "argv": rest }));
        self.set(address, "status", Value::Null);
    }

    /// The program in the terminal ends by itself.
    pub fn exit(&self, address: &str, code: i64) {
        self.set(address, "exit_code", json!(code));
        self.set(address, "reason", json!("exited"));
        self.set(address, "state", json!("finished"));
    }

    /// Puts what the session last did long ago, so that its time in the sidebar stays the same.
    pub fn long_ago(&self, address: &str) {
        let mut state = self.0.lock();
        let terminal = state.terminals.iter_mut().find(|t| t["address"] == address).unwrap();
        terminal["status_ms"] = json!(1_700_000_000_000_i64);
        let record = terminal.clone();
        state.tell("restarted", Some(address), record);
    }

    /// The session its agent was started to go on with.
    fn resumed(&self, address: &str) -> Option<String> {
        let argv = self.terminal(address)["argv"].as_array()?.clone();
        let at = argv.iter().position(|word| word == "--resume")?;
        argv.get(at + 1)?.as_str().map(str::to_string)
    }

    /// The parameters of every call of `method` so far.
    pub fn calls(&self, method: &str) -> Vec<Value> {
        let state = self.0.lock();
        state.calls.iter().filter(|(m, _)| m == method).map(|(_, p)| p.clone()).collect()
    }

    /// How often the screen of the terminal was read so far.
    pub fn reads(&self, address: &str) -> usize {
        self.0.lock().reads.get(address).copied().unwrap_or_default()
    }

    /// Makes the next call of `method` fail.
    pub fn fail_next(&self, method: &str, message: &str) {
        self.0.lock().failures.insert(method.to_string(), message.to_string());
    }

    /// Breaks the connection at the next call of `method`, so that nobody knows what became of it.
    pub fn break_at_next(&self, method: &str) {
        self.0.lock().unanswered = Some(method.to_string());
    }

    /// The core restarts right after it has pasted the next message, or also pressed Enter.
    pub fn restart_after_paste(&self, has_entered: bool) {
        self.0.lock().gone_after = Some(has_entered);
    }

    /// Has calls of `method` take until this is called with `None`.
    pub fn hold(&self, method: Option<&str>) {
        self.0.lock().held = method.map(str::to_string);
    }

    /// Its agent runs for long and never says what it does, as omp's settings may have it.
    pub fn never_reports(&self, address: &str) {
        // The first process is as old as the computer is up.
        self.set(address, "foreground", json!({ "name": "omp", "pid": 1 }));
        self.set(address, "reports", json!(false));
        self.set(address, "status", Value::Null);
    }

    /// omp says what it does once it takes input. Others, such as Codex, may never say.
    fn is_starting(&self, address: &str) -> bool {
        let terminal = self.terminal(address);
        terminal["status"].is_null()
            && terminal["reports"] != false
            && (terminal["agent"] == "omp" || terminal["foreground"]["name"] == "omp")
    }

    /// Has the agent that gets the next message leave it in its input.
    pub fn ignore_next_message(&self) {
        self.0.lock().deaf = true;
    }

    fn ignores_it(&self) -> bool {
        std::mem::take(&mut self.0.lock().deaf)
    }

    /// Agents that are at work take what they are told later, when this is called again.
    pub fn take_late(&self) {
        let late = self.0.lock().late.replace(Vec::new());
        late.into_iter().flatten().for_each(|(address, text)| self.told(&address, &text));
    }

    /// The program in the terminal prints this.
    pub fn print(&self, address: &str, output: &str) {
        let mut state = self.0.lock();
        let screen = state.screens.get_mut(address).unwrap();
        screen.output.extend_from_slice(output.as_bytes());
        screen.show(FRAME_DATA, output.as_bytes());
    }

    pub fn typed(&self, address: &str) -> String {
        String::from_utf8_lossy(&self.0.lock().screens[address].typed).into_owned()
    }

    pub fn pasted(&self, address: &str) -> String {
        String::from_utf8_lossy(&self.0.lock().screens[address].pasted).into_owned()
    }

    pub fn screen_size(&self, address: &str) -> (u16, u16) {
        self.0.lock().screens[address].size
    }

    /// Another window comes to the terminal, or leaves it with `None`.
    pub fn other_window(&self, address: &str, size: Option<(u16, u16)>) {
        let mut state = self.0.lock();
        let screen = state.screens.get_mut(address).unwrap();
        screen.typists.retain(|(id, _)| *id != 0);
        match size {
            Some(size) => screen.touch(0, Some(size)),
            None => screen.follow(),
        }
    }

    /// From now on nobody gets the size from the other window.
    pub fn other_window_keeps(&self, address: &str) {
        self.0.lock().screens.get_mut(address).unwrap().kept = true;
    }

    /// How often the size was asked for, by attaching, resizing, typing or coming to the terminal.
    pub fn size_claims(&self, address: &str) -> usize {
        self.0.lock().screens[address].claims
    }

    /// As over a slow line.
    pub fn resize_takes(&self, address: &str, time: Duration) {
        self.0.lock().screens.get_mut(address).unwrap().resize_takes = time;
    }

    pub fn resizes_heard(&self, address: &str) -> usize {
        self.0.lock().screens[address].resizes_heard
    }

    /// Another window tells the program its size, whether the terminal has that or not.
    pub fn other_window_reports(&self, address: &str, cols: u16, rows: u16) {
        let report = format!("\x1b[48;{rows};{cols};1;1t");
        self.0.lock().screens.get_mut(address).unwrap().pasted.extend(report.bytes());
    }

    /// The size a program has that takes it from the terminals' reports.
    pub fn reported_size(&self, address: &str) -> Option<(u16, u16)> {
        let pasted = self.pasted(address);
        let mut parts = pasted.rsplit_once("\x1b[48;")?.1.split(';');
        let rows = parts.next()?.parse().ok()?;
        Some((parts.next()?.parse().ok()?, rows))
    }

    /// From now on the first paint of the terminal ends with this.
    pub fn replay(&self, address: &str, pictures: &str) {
        self.0.lock().screens.get_mut(address).unwrap().replayed = pictures.into();
    }

    /// The terminal's width, and since when.
    pub fn resized(&self, address: &str) -> Option<(u16, Instant)> {
        let state = self.0.lock();
        let screen = &state.screens[address];
        Some((screen.size.0, screen.resized_at?))
    }

    /// From now on the core shows this and the new width after a resize.
    pub fn reflow_as(&self, address: &str, output: &str) {
        self.0.lock().screens.get_mut(address).unwrap().reflowed = Some(output.into());
    }

    fn serve(&self, stream: UnixStream) {
        let mut writer = stream.try_clone().unwrap();
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        while reader.read_line(&mut line).is_ok_and(|n| n > 0) {
            let request: Value = serde_json::from_str(&line).unwrap();
            line.clear();
            if request["method"] == "events.subscribe" {
                let mut state = self.0.lock();
                let result = json!({ "seq": state.seq, "terminals": state.terminals });
                let reply = json!({ "jsonrpc": "2.0", "id": request["id"], "result": result });
                if writeln!(writer, "{reply}").is_ok() {
                    state.subscribers.push(writer.try_clone().unwrap());
                }
                continue;
            }
            let breaks = self.0.lock().unanswered.take_if(|method| request["method"] == **method);
            if let Some(method) = breaks {
                self.0.lock().calls.push((method, request["params"].clone()));
                return;
            }
            let mut is_late = false;
            while self.0.lock().held.as_deref().is_some_and(|method| request["method"] == *method) {
                is_late = true;
                std::thread::sleep(Duration::from_millis(5));
            }
            // It types nothing for one who has hung up meanwhile.
            if is_late && has_hung_up(&mut reader) {
                return;
            }
            let gone = self.0.lock().gone_after.take_if(|_| request["method"] == "terminal.send");
            if let Some(has_entered) = gone {
                let of = |key: &str| request["params"][key].as_str().unwrap().to_string();
                if has_entered {
                    self.answer("terminal.send", &request["params"]);
                } else {
                    self.paste(&of("terminal"), &of("text"));
                }
                return;
            }
            let framed = request["params"]["framed"] == true;
            let mut reply = self.answer(request["method"].as_str().unwrap(), &request["params"]);
            if framed {
                reply["result"]["framed"] = json!(true);
            }
            reply["id"] = request["id"].clone();
            reply["jsonrpc"] = json!("2.0");
            if writeln!(writer, "{reply}").is_err() {
                return;
            }
            if framed {
                return self.serve_frames(reader, writer);
            }
        }
    }

    fn serve_frames(&self, reader: BufReader<UnixStream>, writer: UnixStream) {
        static VIEWERS: AtomicU64 = AtomicU64::new(1);
        let viewer = VIEWERS.fetch_add(1, Ordering::Relaxed);
        let mut attached = None;
        self.serve_viewer(viewer, &mut attached, reader, writer);
        if let Some(address) = attached {
            let mut state = self.0.lock();
            let screen = state.screens.get_mut(&address).unwrap();
            if screen.typists.iter().any(|(id, _)| *id == viewer) {
                screen.typists.retain(|(id, _)| *id != viewer);
                screen.follow();
            }
        }
    }

    fn serve_viewer(
        &self,
        viewer: u64,
        attached: &mut Option<String>,
        mut reader: BufReader<UnixStream>,
        mut writer: UnixStream,
    ) {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let (frames, used) = decode_frames(&buf);
            buf.drain(..used);
            for frame in frames {
                let Some(address) = &*attached else {
                    let request: Value = serde_json::from_slice(&frame.payload).unwrap();
                    let params = &request["params"];
                    let address = params["terminal"].as_str().unwrap().to_string();
                    let result = json!({
                        "channel": CHANNEL,
                        "automatic_input": true,
                        "resize_notifications": true,
                    });
                    let reply = json!({ "id": request["id"], "result": result }).to_string();
                    let _ = writer.write_all(&encode_frame(0, FRAME_DATA, reply.as_bytes()));
                    let mut state = self.0.lock();
                    let screen = state.screens.get_mut(&address).unwrap();
                    if params["observe"] == true && params["resize_notifications"].is_null() {
                        // Someone who only looks where the cursor is, in the input below all else.
                        drop(state);
                        let input = self.in_input(&address);
                        let input = input.trim_end_matches('\n').replace('\n', "\r\n  ");
                        let row = input.matches('\n').count() + 3;
                        let paint = format!("\x18\x1b[!p\x1b[H\x1b[2Ja reply\r\n─────\r\n❯ {input}\x1b[{row};999H");
                        let _ = writer.write_all(&encode_frame(CHANNEL, FRAME_DATA, paint.as_bytes()));
                        *attached = Some(address);
                        continue;
                    }
                    if params["observe"] == true {
                        let shown = writer.try_clone().unwrap();
                        let (cols, rows) = screen.size;
                        let mut output = b"\x18\x1b[!p\x1b[H\x1b[2J".to_vec();
                        output.extend(without_pictures(&screen.output));
                        output.extend_from_slice(&screen.replayed);
                        let _ = writer.write_all(&encode_frame(CHANNEL, FRAME_RESIZE, &size(cols, rows)));
                        let _ = writer.write_all(&encode_frame(CHANNEL, FRAME_DATA, &output));
                        screen.viewers.push(shown);
                    } else {
                        let of = |key: &str| params[key].as_u64().unwrap() as u16;
                        screen.touch(viewer, Some((of("cols"), of("rows"))));
                    }
                    drop(state);
                    *attached = Some(address);
                    continue;
                };
                if frame.frame_type == FRAME_AUTOMATIC_INPUT {
                    // The real one reads no further once it can't write to a viewer that has gone.
                    std::thread::sleep(Duration::from_millis(50));
                    if writer.write_all(&encode_frame(CHANNEL, FRAME_DATA, b"")).is_err() {
                        return;
                    }
                }
                if frame.frame_type == FRAME_RESIZE {
                    let time = {
                        let mut state = self.0.lock();
                        let screen = state.screens.get_mut(address).unwrap();
                        screen.resizes_heard += 1;
                        screen.resize_takes
                    };
                    std::thread::sleep(time);
                }
                let mut state = self.0.lock();
                let screen = state.screens.get_mut(address).unwrap();
                match frame.frame_type {
                    FRAME_CLOSE => {
                        let _ = writer.write_all(&encode_frame(CHANNEL, FRAME_CLOSE, b""));
                    }
                    FRAME_DATA => {
                        screen.typed.extend_from_slice(&frame.payload);
                        screen.touch(viewer, None);
                    }
                    FRAME_AUTOMATIC_INPUT => {
                        screen.pasted.extend_from_slice(&frame.payload);
                        let typed = String::from_utf8_lossy(&frame.payload).into_owned();
                        let paste = typed.strip_prefix("\x1b[200~").and_then(|p| p.strip_suffix("\x1b[201~"));
                        match paste {
                            Some(text) => {
                                drop(state);
                                self.paste(address, text);
                            }
                            None => screen.input.extend_from_slice(&frame.payload),
                        }
                    }
                    FRAME_FOCUS => {
                        screen.focused = frame.payload == [1];
                        if screen.focused {
                            screen.touch(viewer, None);
                        }
                    }
                    FRAME_RESIZE => {
                        let p = &frame.payload;
                        let new = (u16::from_le_bytes([p[0], p[1]]), u16::from_le_bytes([p[2], p[3]]));
                        screen.touch(viewer, Some(new));
                    }
                    _ => {}
                }
            }
            match reader.read(&mut chunk) {
                Ok(n) if n > 0 => buf.extend_from_slice(&chunk[..n]),
                _ => return,
            }
        }
    }

    fn answer(&self, method: &str, params: &Value) -> Value {
        let reads = matches!(
            method,
            "hello" | "terminal.list" | "terminal.get" | "doc.get" | "terminal.read" | "machine.exec"
                | "machine.list"
        );
        if !reads {
            let mut params = params.clone();
            // What the agent gets with this Enter.
            if method == "terminal.send" {
                let address = params["terminal"].as_str().unwrap();
                let ahead = if self.terminal(address).is_null() { String::new() } else { self.words_ahead(address) };
                params["text"] = json!(format!("{ahead}{}", params["text"].as_str().unwrap()));
            }
            self.0.lock().calls.push((method.to_string(), params));
        }
        if method == "terminal.read" {
            let address = params["terminal"].as_str().unwrap().to_string();
            *self.0.lock().reads.entry(address).or_default() += 1;
        }
        if let Some(message) = self.0.lock().failures.remove(method) {
            return error("failed", &message);
        }
        let address = params["terminal"].as_str().unwrap_or("").to_string();
        if !address.is_empty() && self.terminal(&address).is_null() {
            return error("not_found", "no such terminal");
        }
        let result = match method {
            "hello" => json!({
                "core": { "id": "fake", "name": "test-mac" },
                "version": "0.1.23",
                "generation": 1,
                "methods": karas_core::herdr::core_setup::METHODS,
            }),
            "terminal.list" => json!({ "terminals": self.0.lock().terminals }),
            "machine.list" => json!({ "machines": [{ "name": "win" }, { "name": "linux" }] }),
            "terminal.get" => self.terminal(&address),
            "terminal.run" => {
                let address = self.start(params);
                self.terminal(&address)
            }
            "terminal.kill" => {
                self.set(&address, "reason", json!("killed"));
                self.set(&address, "state", json!("finished"));
                json!({})
            }
            "terminal.interrupt" => {
                self.set(&address, "status", json!({ "state": "idle" }));
                json!({})
            }
            "terminal.send" => {
                let (turn, text) = (self.terminal(&address)["turn"].clone(), params["text"].as_str().unwrap());
                let status = self.terminal(&address)["status"].clone();
                let mut started = Value::Null;
                if self.terminal(&address)["foreground"]["name"] == "zsh" {
                    // The shell starts an agent. What else it is told is no message to one.
                    if text.starts_with(" 'omp' '--resume' ") {
                        self.set(&address, "foreground", json!({ "name": "omp" }));
                        let core = self.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(700));
                            core.set(&address, "status", json!({ "state": "idle" }));
                        });
                    }
                } else if self.is_starting(&address) {
                    // It leaves it in its input.
                } else if !self.paste(&address, text) || self.ignores_it() {
                    started = json!(false);
                } else if self.0.lock().late.is_some() {
                    let (text, _) = self.take_input(&address);
                    self.0.lock().late.as_mut().unwrap().push((address.clone(), text));
                } else {
                    self.told(&address, "");
                    // The core takes one that says nothing for idle if another in the same terminal
                    // had told what it does.
                    if status.is_null() && self.terminal(&address)["reported"] == true {
                        started = json!(false);
                    }
                }
                json!({ "turn": turn, "status": status["state"], "started": started })
            }
            "terminal.label" => {
                let mut labels = self.terminal(&address)["labels"].clone();
                for (key, value) in params["labels"].as_object().unwrap() {
                    labels[key] = value.clone();
                }
                self.set(&address, "labels", labels);
                json!({})
            }
            "machine.exec" => {
                let argv: Vec<&str> =
                    params["argv"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
                let there = self.0.lock().home.join(params["on"].as_str().unwrap());
                let mut program = std::process::Command::new(argv[0]);
                let out = program.args(&argv[1..]).env("HOME", there).output().unwrap();
                json!({
                    "code": out.status.code(),
                    "stdout": BASE64.encode(out.stdout),
                    "stderr": BASE64.encode(out.stderr),
                })
            }
            "terminal.keys" => {
                if self.terminal(&address)["foreground"]["name"] == "sh" {
                    self.set(&address, "foreground", json!({ "name": "zsh", "argv": ["/bin/zsh", "-l"] }));
                }
                let is_full = !self.0.lock().screens[&address].input.is_empty();
                if params["keys"] == json!(["ctrl+c"]) && is_full {
                    if !self.0.lock().keeps_input {
                        self.0.lock().screens.get_mut(&address).unwrap().input.clear();
                    }
                // An agent leaves at the second.
                } else if params["keys"] == json!(["ctrl+c"]) {
                    let presses = self.0.lock().calls.iter().filter(|(method, p)| {
                        method == "terminal.keys" && p["terminal"] == address && p["keys"] == params["keys"]
                    }).count();
                    if presses == 2 {
                        self.exit(&address, 0);
                    }
                }
                json!({})
            }
            "terminal.read" => json!({ "text": self.terminal(&address)["screen"] }),
            "terminal.put" if self.0.lock().keeps_files => {
                let file = self.0.lock().home.join("uploads").join(params["name"].as_str().unwrap());
                fs::create_dir_all(file.parent().unwrap()).unwrap();
                fs::write(&file, BASE64.decode(params["data"].as_str().unwrap()).unwrap()).unwrap();
                json!({ "path": file })
            }
            "terminal.put" => json!({ "path": format!("/uploads/{}", params["name"].as_str().unwrap()) }),
            "doc.get" => {
                let state = self.0.lock();
                let (value, version) =
                    state.docs.get(params["name"].as_str().unwrap()).cloned().unwrap_or_default();
                json!({ "value": value, "version": version })
            }
            "doc.set" => {
                let mut state = self.0.lock();
                let name = params["name"].as_str().unwrap();
                let doc = state.docs.entry(name.to_string()).or_default();
                if params["version"].as_u64() != Some(doc.1) {
                    return error("conflict", "the document changed");
                }
                *doc = (params["value"].clone(), doc.1 + 1);
                let version = doc.1;
                state.tell("doc", None, json!({ "name": name, "version": version }));
                json!({ "version": version })
            }
            _ => return error("unknown_method", method),
        };
        json!({ "result": result })
    }
}

/// Whether nobody waits for an answer anymore.
fn has_hung_up(reader: &mut BufReader<UnixStream>) -> bool {
    reader.get_ref().set_nonblocking(true).unwrap();
    let is_over = reader.fill_buf().is_ok_and(<[u8]>::is_empty);
    reader.get_ref().set_nonblocking(false).unwrap();
    is_over
}

fn size(cols: u16, rows: u16) -> [u8; 4] {
    let ([a, b], [c, d]) = (cols.to_le_bytes(), rows.to_le_bytes());
    [a, b, c, d]
}

fn error(kind: &str, message: &str) -> Value {
    json!({ "error": { "code": -32000, "message": message, "data": { "kind": kind } } })
}
