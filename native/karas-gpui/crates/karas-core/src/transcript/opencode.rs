//! OpenCode's conversations. It keeps all of them in one SQLite database rather than in a file each.

use rusqlite::{Connection, OpenFlags, OptionalExtension};

use super::*;

pub(super) fn is_opencode(pane: &HerdrPane) -> bool {
    pane.display_agent() == "opencode"
}

pub(super) fn database(home: &Path) -> PathBuf {
    let data = std::env::var_os("XDG_DATA_HOME").filter(|dir| !dir.is_empty());
    let data = data.map_or_else(|| home.join(".local/share"), PathBuf::from);
    data.join("opencode/opencode.db")
}

/// The files that change when something is written to the database `path`.
pub(super) fn files_of(path: &Path) -> Vec<PathBuf> {
    let mut log = path.as_os_str().to_owned();
    log.push("-wal");
    vec![path.to_path_buf(), log.into()]
}

/// When the database was last written to. Opening it may leave an empty log, which says nothing.
fn written_at(path: &Path) -> Option<u64> {
    let files = files_of(path).into_iter().filter_map(|file| fs::metadata(file).ok());
    let written = files.filter(|meta| meta.len() > 0).filter_map(|meta| meta.modified().ok());
    let at = written.max()?.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    Some(at.as_nanos() as u64)
}

fn open(path: &Path) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
}

/// What a session is called until its first answer gives it a title.
const UNTITLED: &str = "New session - ";

struct Session {
    id: String,
    folder: String,
    title: String,
}

/// The pane's session. Without an id it is the latest in the pane's folder that the title of the
/// terminal names, or the one it was `before` if that has the same title. Without a title it is one
/// that began since the terminal was started: others may be at work in that folder.
fn find(
    db: &Connection,
    pane: &HerdrPane,
    before: Option<&String>,
) -> rusqlite::Result<Option<Session>> {
    let session = |row: &rusqlite::Row| {
        Ok(Session { id: row.get(0)?, folder: row.get(1)?, title: row.get(2)? })
    };
    let id = pane.session_id.trim();
    if !id.is_empty() {
        // An id taken from a command line comes without what is before its `_`.
        let named = "SELECT id, directory, title FROM session WHERE id IN (?1, 'ses_' || ?1)";
        return db.query_row(named, [id], session).optional();
    }
    let real = canonical_or_clean(Path::new(&pane.cwd));
    let mut all = db.prepare(
        "SELECT id, directory, title, parent_id IS NULL AND time_created >= ?3 FROM session
         WHERE directory IN (?1, ?2) ORDER BY time_updated DESC",
    )?;
    let mut rows = all.query((&pane.cwd, real.to_string_lossy(), pane.created_ms))?;
    let mut latest = None;
    while let Some(row) = rows.next()? {
        let (found, new) = (session(row)?, row.get(3)?);
        let shown = match pane.title.strip_prefix("OC | ") {
            // Long ones are cut off.
            Some(said) => {
                said == found.title
                    || said.strip_suffix("...").is_some_and(|start| found.title.starts_with(start))
            }
            // Its start screen has the same title as a session without one.
            None if pane.title == "OpenCode" => new && found.title.starts_with(UNTITLED),
            None => new,
        };
        if shown && before.is_none_or(|id| *id == found.id) {
            return Ok(Some(found));
        }
        if shown && latest.is_none() {
            latest = Some(found);
        }
    }
    Ok(latest)
}

/// Notes on OpenCode's panes which session is theirs and how it is doing. The core knows neither.
/// `sessions` has the ones they were last found to be, by address.
pub(super) fn mark(path: &Path, panes: &mut [HerdrPane], sessions: &mut HashMap<String, String>) {
    let mut panes = panes.iter_mut().filter(|p| p.machine().is_none() && is_opencode(p)).peekable();
    if panes.peek().is_none() || !path.exists() {
        return;
    }
    let marked = open(path).and_then(|db| panes.try_for_each(|pane| mark_pane(&db, pane, sessions)));
    if let Err(err) = marked {
        log::warn!("how OpenCode is doing can't be read: {err}");
    }
}

fn mark_pane(
    db: &Connection,
    pane: &mut HerdrPane,
    sessions: &mut HashMap<String, String>,
) -> rusqlite::Result<()> {
    let Some(session) = find(db, pane, sessions.get(&pane.address))? else { return Ok(()) };
    sessions.insert(pane.address.clone(), session.id.clone());
    if !session.title.starts_with(UNTITLED) {
        pane.title = session.title;
    }
    let last = "SELECT time_created, data FROM message WHERE session_id = ?1
                ORDER BY time_created DESC, id DESC LIMIT 1";
    let last = db
        .query_row(last, [&session.id], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))
        .optional()?;
    if let Some((began, last)) = last
        && let Ok(last) = serde_json::from_str::<Value>(&last)
    {
        let ended = last["time"]["completed"].as_i64();
        // Between two steps of an answer the last one is complete.
        let goes_on = last.get("error").is_none()
            && (ended.is_none() || last["finish"] == "tool-calls")
            // One that was killed never writes how it ended.
            && began >= pane.created_ms;
        // As long as the core tells nothing of its turns.
        if pane.status == "idle" && pane.turns == 0 {
            pane.status = if goes_on { "working" } else { "done" }.to_string();
            pane.last_active_ms = pane.last_active_ms.max(ended.unwrap_or(began));
            pane.turns = db.query_row(
                "SELECT count(*) FROM message WHERE session_id = ?1
                 AND json_extract(data, '$.role') = 'user' AND time_created >= ?2",
                (&session.id, pane.created_ms),
                |row| row.get::<_, i64>(0),
            )? as u64;
        }
        if !goes_on && began >= pane.created_ms {
            pane.error = error_of(&last).unwrap_or_default();
        }
    }
    pane.session_id = session.id;
    Ok(())
}

pub(super) fn load(
    path: PathBuf,
    pane: &HerdrPane,
    limit: usize,
    known: Option<&(PathBuf, u64)>,
) -> TranscriptLoad {
    // Asked first: what is written while it is read makes for another read.
    let Some(version) = written_at(&path) else {
        return TranscriptLoad::Missing;
    };
    if known.is_some_and(|(known, at)| *known == path && *at == version) {
        return TranscriptLoad::Unchanged;
    }
    match read(&path, pane) {
        Ok(Some(mut shown)) => {
            shown.total_items = shown.items.len();
            if limit > 0 {
                shown.items.drain(..shown.total_items.saturating_sub(limit));
            }
            shown.file_path = Some(path);
            shown.file_len = version;
            TranscriptLoad::Loaded(shown)
        }
        Ok(None) => TranscriptLoad::Missing,
        Err(err) => {
            log::warn!("OpenCode's conversations can't be read: {err}");
            TranscriptLoad::Missing
        }
    }
}

/// Why a message failed, unless a person stopped it.
fn error_of(message: &Value) -> Option<String> {
    let error = message.get("error")?;
    let name = error["name"].as_str().unwrap_or("Error");
    if name == "MessageAbortedError" {
        return None;
    }
    let text = non_empty_str(error["data"].get("message")).unwrap_or_else(|| name.to_string());
    Some(truncate_chars(&text, MAX_NOTICE_CHARS))
}

fn read(path: &Path, pane: &HerdrPane) -> rusqlite::Result<Option<TranscriptSnapshot>> {
    let mut db = open(path)?;
    // Messages and their parts as of the same moment.
    let db = db.transaction()?;
    let Some(Session { id: session, folder, .. }) = find(&db, pane, None)? else { return Ok(None) };

    let mut parts: HashMap<String, Vec<(String, Value)>> = HashMap::new();
    let mut all = db.prepare("SELECT message_id, id, data FROM part WHERE session_id = ?1 ORDER BY id")?;
    let mut rows = all.query([&session])?;
    while let Some(row) = rows.next()? {
        if let Ok(part) = serde_json::from_str(row.get_ref(2)?.as_str()?) {
            parts.entry(row.get(0)?).or_default().push((row.get(1)?, part));
        }
    }

    let mut shown = TranscriptSnapshot {
        settings: AgentSettings {
            git_branch: git_branch_of(Path::new(&folder)),
            cwd: folder,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut all = db.prepare(
        "SELECT id, time_created, data FROM message WHERE session_id = ?1
         ORDER BY time_created, id",
    )?;
    let mut rows = all.query([&session])?;
    while let Some(row) = rows.next()? {
        let (id, at): (String, i64) = (row.get(0)?, row.get(1)?);
        let Ok(message) = serde_json::from_str::<Value>(row.get_ref(2)?.as_str()?) else {
            continue;
        };
        let parts = parts.remove(&id).unwrap_or_default();
        match message["role"].as_str() {
            Some("user") => add_question(id, at, &parts, &mut shown),
            Some("assistant") => add_answer(id, at, &message, parts, &mut shown),
            _ => {}
        }
    }
    shown.session_id = session;
    Ok(Some(shown))
}

fn time_of(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).map(|at| at.to_rfc3339()).unwrap_or_default()
}

fn add_question(id: String, at: i64, parts: &[(String, Value)], shown: &mut TranscriptSnapshot) {
    let (mut texts, mut images) = (Vec::new(), Vec::new());
    let mut compacted = false;
    for (_, part) in parts {
        match part["type"].as_str() {
            // What OpenCode itself adds for the model.
            Some("text") if part["synthetic"] == true || part["ignored"] == true => {}
            Some("text") => texts.extend(part["text"].as_str()),
            Some("file") if part["mime"].as_str().is_some_and(|m| m.starts_with("image/")) => {
                images.extend(part["url"].as_str().map(str::to_string));
            }
            Some("compaction") => compacted = true,
            _ => {}
        }
    }
    let kind = if compacted {
        ChatItemKind::Notice { text: "Context compacted".to_string() }
    } else if let Some(said) = user_message(&texts.join("\n"), images, &shown.items) {
        said
    } else {
        return;
    };
    shown.items.push(ChatItem { id, time: time_of(at), kind });
}

fn add_answer(
    id: String,
    at: i64,
    message: &Value,
    parts: Vec<(String, Value)>,
    shown: &mut TranscriptSnapshot,
) {
    if let (Some(provider), Some(model)) = (message["providerID"].as_str(), message["modelID"].as_str()) {
        shown.settings.model = format!("{provider}/{model}");
    }
    let tokens = &message["tokens"];
    let count = |v: &Value| v.as_u64().unwrap_or(0) as usize;
    let used = [&tokens["input"], &tokens["output"], &tokens["cache"]["read"], &tokens["cache"]["write"]];
    // Nothing yet while it is being written.
    let used: usize = used.into_iter().map(count).sum();
    if used > 0 {
        shown.settings.context_tokens = used;
    }

    for (id, mut part) in parts {
        let words = || non_empty_str(part.get("text"));
        let (at, kind) = match part["type"].as_str() {
            // The gist of what came before, for the model to go on with.
            Some("text") if message["summary"] == true => continue,
            Some("text") => (at, words().map(|text| ChatItemKind::Assistant { text })),
            Some("reasoning") => (at, words().map(|text| ChatItemKind::Thinking {
                text: truncate_chars(&text, MAX_THINKING_CHARS),
            })),
            Some("tool") => {
                let call = tool_call(&mut part, at);
                if call.done
                    && !call.is_error
                    && let Some(todos) = extract_todos_from_tool_input(&call.name, &call.input, true)
                {
                    shown.todos = todos;
                }
                (call.started_ms.unwrap_or(at), Some(ChatItemKind::Tool(call)))
            }
            _ => continue,
        };
        if let Some(kind) = kind {
            shown.items.push(ChatItem { id, time: time_of(at), kind });
        }
    }
    let ended = match error_of(message) {
        Some(text) => ChatItemKind::Error { text },
        None if message.get("error").is_some() => {
            ChatItemKind::Notice { text: "Interrupted".to_string() }
        }
        None => return,
    };
    shown.items.push(ChatItem { id: format!("{id}:end"), time: time_of(at), kind: ended });
}

fn tool_call(part: &mut Value, at: i64) -> ToolCall {
    let name = match part["tool"].as_str().unwrap_or("tool") {
        "bash" => "Bash",
        "read" => "Read",
        "edit" => "Edit",
        "write" => "Write",
        "grep" => "Grep",
        "glob" => "Glob",
        "webfetch" => "WebFetch",
        "websearch" => "WebSearch",
        "task" => "Task",
        "todowrite" => "TodoWrite",
        "skill" => "Skill",
        other => other,
    }
    .to_string();
    let id = part["callID"].as_str().unwrap_or_default().to_string();
    let state = &mut part["state"];
    let mut input = state["input"].take();
    if let Some(input) = input.as_object_mut() {
        for (theirs, ours) in [
            ("filePath", "file_path"),
            ("oldString", "old_string"),
            ("newString", "new_string"),
            ("patchText", "patch"),
        ] {
            if let Some(value) = input.remove(theirs) {
                input.insert(ours.to_string(), value);
            }
        }
    }

    let details = &state["metadata"];
    let (done, failed) = match state["status"].as_str() {
        Some("completed") => (true, false),
        Some("error") => (true, true),
        _ => (false, false),
    };
    let exit = details["exit"].as_i64().filter(|code| done && *code != 0);
    let output = state["output"].as_str().unwrap_or_default();
    let output = match name.as_str() {
        _ if failed => state["error"].as_str().unwrap_or_default(),
        // Without the tags and line numbers that are for the model.
        "Read" => details["display"]["text"].as_str().unwrap_or(output),
        "Task" => between(output, "<task_result>", "</task_result>").unwrap_or(output),
        _ => output,
    };
    let mut output = strip_ansi(output.trim_matches('\n'));
    if let Some(code) = exit {
        output.push_str(&format!("\n\nCommand exited with code {code}"));
    }

    let mut diffs = file_diffs(details);
    for diff in &mut diffs {
        let lines = diff.text.lines();
        let said = lines.filter(|line| !line.starts_with("Index: ") && !line.starts_with("======="));
        diff.text = said.collect::<Vec<_>>().join("\n");
    }
    let (diff_added, diff_removed) = compute_tool_diff(&name, &input, Some(details));
    let files = state["attachments"].as_array().into_iter().flatten();
    let pictures = files.filter(|file| file["mime"].as_str().is_some_and(|m| m.starts_with("image/")));
    let images = pictures.map(|file| file["url"].as_str().unwrap_or_default().into()).collect();
    let mut call = ToolCall {
        id,
        summary: summarize_tool(&name, &input, diff_added, diff_removed),
        name,
        input,
        images,
        is_error: failed || exit.is_some(),
        done,
        diff_added,
        diff_removed,
        diffs,
        started_ms: state["time"]["start"].as_i64().or(Some(at)),
        ended_ms: state["time"]["end"].as_i64(),
        ..Default::default()
    };
    call.result = clip_result(call.kind(), &output).filter(|_| done);
    call
}

fn between<'a>(text: &'a str, from: &str, to: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(from)?;
    Some(rest.split_once(to)?.0.trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use uuid::Uuid;

    /// As OpenCode 1.18 makes them, without what isn't read.
    const TABLES: &str = "PRAGMA journal_mode = WAL;
        CREATE TABLE session (id TEXT PRIMARY KEY, parent_id TEXT, directory TEXT, time_created INTEGER,
            time_updated INTEGER, title TEXT);
        CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, data TEXT);
        CREATE TABLE part (id TEXT PRIMARY KEY, message_id TEXT, session_id TEXT, data TEXT);";

    struct Written(PathBuf, Connection, Mutex<HashMap<String, String>>);

    impl Drop for Written {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.0.parent().unwrap());
        }
    }

    impl Written {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("karas-opencode-{}", Uuid::new_v4()));
            fs::create_dir_all(&dir).unwrap();
            let path = dir.join("opencode.db");
            let db = Connection::open(&path).unwrap();
            db.execute_batch(TABLES).unwrap();
            Self(path, db, Mutex::default())
        }

        fn session(&self, id: &str, parent: Option<&str>, folder: &str, at: i64) {
            let row = (id, parent, folder, at, format!("About {id}"));
            self.1.execute("INSERT INTO session VALUES (?1, ?2, ?3, ?4, ?4, ?5)", row).unwrap();
        }

        fn marked(&self, pane: HerdrPane) -> HerdrPane {
            let mut panes = [pane];
            mark(&self.0, &mut panes, &mut self.2.lock());
            let [pane] = panes;
            pane
        }

        /// A message of the session `s`, later than those before it.
        fn message(&self, id: &str, data: Value, parts: &[Value]) {
            let at = 1000 + self.1.query_row("SELECT count(*) FROM message", [], |r| r.get::<_, i64>(0)).unwrap();
            let row = (id, at, data.to_string());
            self.1.execute("INSERT INTO message VALUES (?1, 's', ?2, ?3)", row).unwrap();
            for (n, part) in parts.iter().enumerate() {
                let row = (format!("{id}-{n}"), id, part.to_string());
                self.1.execute("INSERT INTO part VALUES (?1, ?2, 's', ?3)", row).unwrap();
            }
        }

        fn load(&self, pane: &HerdrPane, known: Option<&(PathBuf, u64)>) -> TranscriptLoad {
            load(self.0.clone(), pane, 0, known)
        }

        fn shown(&self, pane: &HerdrPane) -> TranscriptSnapshot {
            match self.load(pane, None) {
                TranscriptLoad::Loaded(shown) => shown,
                _ => panic!("nothing was read"),
            }
        }
    }

    fn pane(session: &str, folder: &str) -> HerdrPane {
        HerdrPane {
            agent: "opencode".into(),
            session_id: session.into(),
            cwd: folder.into(),
            created_ms: 100,
            status: "idle".into(),
            ..Default::default()
        }
    }

    fn tool(name: &str, state: Value) -> Value {
        json!({ "type": "tool", "tool": name, "callID": format!("call_{name}"), "state": state })
    }

    #[test]
    fn a_conversation_is_read_with_what_its_tools_did() {
        let db = Written::new();
        db.session("s", None, "/work", 200);
        db.message("m1", json!({ "role": "user" }), &[
            json!({ "type": "text", "text": "Fix the file" }),
            json!({ "type": "text", "text": "Called the Read tool", "synthetic": true }),
            json!({ "type": "file", "mime": "image/png", "url": "data:image/png;base64,AA" }),
        ]);
        let tokens = json!({ "input": 1000, "output": 20, "cache": { "read": 5, "write": 0 } });
        let answer = json!({ "role": "assistant", "providerID": "fake", "modelID": "m", "tokens": tokens });
        let diff = "Index: /work/a.rs\n===================================================================\n--- /work/a.rs\n+++ /work/a.rs\n@@ -1,3 +1,3 @@\n fn main() {\n-    old();\n+    new();\n }\n";
        db.message("m2", answer, &[
            json!({ "type": "step-start" }),
            json!({ "type": "reasoning", "text": "Thinking" }),
            tool("read", json!({
                "status": "completed",
                "input": { "filePath": "/work/a.rs" },
                "output": "<content>\n1: old();\n</content>",
                "metadata": { "display": { "type": "file", "text": "old();" } },
                "attachments": [
                    { "type": "file", "mime": "application/pdf", "url": "data:application/pdf;base64,AA" },
                    { "type": "file", "mime": "image/png", "url": "data:image/png;base64,AA" },
                ],
                "time": { "start": 1500, "end": 1700 },
            })),
            tool("bash", json!({
                "status": "completed",
                "input": { "command": "echo hi; exit 3" },
                "output": "hi\n",
                "metadata": { "exit": 3 },
            })),
            tool("edit", json!({
                "status": "completed",
                "input": { "filePath": "/work/a.rs", "oldString": "old", "newString": "new" },
                "output": "Edit applied successfully.",
                "metadata": { "diff": diff },
            })),
            tool("todowrite", json!({
                "status": "completed",
                "input": { "todos": [{ "content": "One", "status": "in_progress" }] },
                "output": "[]",
            })),
            tool("task", json!({
                "status": "completed",
                "input": { "description": "Look around" },
                "output": "<task id=\"x\">\n<task_result>\nFound it.\n</task_result>\n</task>",
            })),
            tool("glob", json!({ "status": "error", "input": {}, "error": "no such folder" })),
            tool("grep", json!({ "status": "running", "input": { "pattern": "x" } })),
            json!({ "type": "text", "text": "All done." }),
        ]);

        let shown = db.shown(&pane("s", ""));
        assert_eq!((shown.session_id.as_str(), shown.total_items), ("s", 10));
        assert_eq!(shown.settings.model, "fake/m");
        assert_eq!(shown.settings.context_tokens, 1025);
        assert_eq!(shown.todos.iter().map(|t| t.content.as_str()).collect::<Vec<_>>(), ["One"]);
        assert!(matches!(&shown.items[0].kind,
            ChatItemKind::User { text, images, .. } if text == "Fix the file" && images.len() == 1));
        assert!(matches!(&shown.items[9].kind, ChatItemKind::Assistant { text } if text == "All done."));

        let call = |name: &str| {
            let calls = shown.items.iter().filter_map(|item| match &item.kind {
                ChatItemKind::Tool(call) => Some(call),
                _ => None,
            });
            calls.into_iter().find(|call| call.name == name).unwrap()
        };
        let result = |name: &str| (call(name).result.as_deref(), call(name).is_error);
        assert_eq!(result("Read"), (Some("old();"), false));
        assert_eq!(call("Read").elapsed_ms(0), Some(200));
        assert_eq!(call("Read").images, ["data:image/png;base64,AA".into()]);
        assert_eq!(result("Bash"), (Some("hi\n\nCommand exited with code 3"), true));
        assert_eq!(result("Task"), (Some("Found it."), false));
        assert_eq!(result("Glob"), (Some("no such folder"), true));
        assert_eq!((result("Grep"), call("Grep").done), ((None, false), false));
        let edit = call("Edit");
        assert_eq!((edit.diff_added, edit.diff_removed), (1, 1));
        assert!(edit.diffs[0].text.starts_with("--- /work/a.rs\n"), "{:?}", edit.diffs);
    }

    #[test]
    fn a_session_is_found_by_its_folder_and_read_again_when_it_goes_on() {
        let db = Written::new();
        db.session("before", None, "/work", 50);
        // It is still at work, in another terminal.
        db.1.execute("UPDATE session SET time_updated = 150", []).unwrap();
        assert!(matches!(db.load(&pane("", "/work"), None), TranscriptLoad::Missing));
        db.session("s", None, "/work", 200);
        db.session("child", Some("s"), "/work", 300);
        db.session("elsewhere", None, "/other", 400);

        let shown = db.shown(&pane("", "/work"));
        assert_eq!(shown.session_id, "s");
        let known = (shown.file_path.unwrap(), shown.file_len);
        assert!(matches!(db.load(&pane("", "/work"), Some(&known)), TranscriptLoad::Unchanged));

        let error = |name: &str| json!({ "name": name, "data": { "message": "no credit" } });
        db.message("m1", json!({ "role": "assistant", "error": error("MessageAbortedError") }), &[]);
        assert!(matches!(db.load(&pane("", "/work"), Some(&known)), TranscriptLoad::Loaded(_)));
        assert_eq!(db.marked(pane("s", "")).error, "");
        db.message("m2", json!({ "role": "assistant", "error": error("APIError") }), &[]);
        assert_eq!(db.marked(pane("s", "")).error, "no credit");
        let kinds: Vec<_> = db.shown(&pane("s", "")).items.into_iter().map(|item| item.kind).collect();
        assert!(matches!(&kinds[..], [
            ChatItemKind::Notice { .. },
            ChatItemKind::Error { text },
        ] if text == "no credit"));
    }

    #[test]
    fn a_pane_shows_the_session_its_title_names_and_whether_it_works() {
        let db = Written::new();
        db.session("s", None, "/work", 50);
        db.session("later", None, "/work", 300);
        let titled = |title: &str| {
            db.marked(HerdrPane { title: title.into(), last_active_ms: 100, ..pane("", "/work") })
        };
        assert_eq!(titled("OC | Abo...").session_id, "later");
        assert_eq!(titled("OC | About s").session_id, "s");
        assert_eq!(titled("OC | Abo...").session_id, "s", "another of that name took its place");
        assert_eq!(titled("OpenCode").session_id, "");
        assert_eq!(titled("zsh").session_id, "later");

        let state = || {
            let pane = titled("OC | About s");
            (pane.status, pane.turns, pane.last_active_ms)
        };
        assert_eq!(state(), ("idle".into(), 0, 100));
        db.message("m1", json!({ "role": "user" }), &[]);
        assert_eq!(state(), ("working".into(), 1, 1000));
        let step = |finish: &str| {
            json!({ "role": "assistant", "finish": finish, "time": { "completed": 2000 } })
        };
        db.message("m2", step("tool-calls"), &[]);
        assert_eq!(state(), ("working".into(), 1, 2000));
        db.message("m3", step("stop"), &[]);
        assert_eq!(state(), ("done".into(), 1, 2000));
        db.message("m4", json!({ "role": "user" }), &[]);
        let mut restarted = pane("s", "");
        restarted.created_ms = 5000;
        assert_eq!(db.marked(restarted).status, "done");
    }
}
