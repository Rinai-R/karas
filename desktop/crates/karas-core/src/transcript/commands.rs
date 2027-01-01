//! The commands of one shell call. omp records with a call how each of them went and what each
//! printed; its extension of ours tells the same while they run.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use serde_json::Value;

use super::{ToolKind, clip_result, strip_ansi};
use crate::system::config::karas_config_dir;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandState {
    Pending,
    Running,
    Done,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// As written. Starts with the `&&` or `||` that joins it to the one before.
    pub text: String,
    pub state: CommandState,
    pub exit_code: Option<i64>,
    /// When it began and ended, in milliseconds since the call began.
    pub from_ms: Option<i64>,
    pub to_ms: Option<i64>,
    pub output: Option<String>,
}

/// The commands of a call and what each printed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Commands {
    pub list: Vec<Command>,
    /// Each output is with its command. Otherwise only the call's result has all of it.
    pub outputs_known: bool,
}

/// A command among the nodes of its unit.
struct Place {
    unit: usize,
    node: usize,
}

impl Commands {
    /// Reads omp's `ShellTrace`. Empty if it isn't one this can read.
    pub(super) fn read(trace: &Value) -> Self {
        let mut found = Self { list: Vec::new(), outputs_known: trace["historyTruncated"] != true };
        let (Some(script), Some(units)) = (trace["script"].as_str(), trace["units"].as_array()) else {
            return Self::default();
        };
        let (mut places, mut read_to) = (Vec::new(), 0);
        for (at, unit) in units.iter().enumerate() {
            // Without a place in the script it is the body of a function or a file that was run.
            let Some(start) = unit["at"].as_u64() else { continue };
            let Some(added) = read_unit(script, start as usize, unit) else {
                return Self::default();
            };
            let bytes = unit["bytes"].as_u64().unwrap_or(0) as usize;
            read_to = read_to.max(start as usize + bytes);
            for (node, command) in added {
                places.push(Place { unit: at, node });
                found.list.push(command);
            }
        }
        found.take_outputs(trace, units, &places);
        // omp takes the script apart only as far as it has got.
        let rest = script.get(read_to..).unwrap_or("").trim_matches([';', '\n', ' ']);
        let is_code = |line: &str| !line.trim().is_empty() && !line.trim().starts_with('#');
        if !found.list.is_empty() && rest.lines().any(is_code) {
            found.list.push(Command {
                text: rest.to_string(),
                state: CommandState::Pending,
                exit_code: None,
                from_ms: None,
                to_ms: None,
                output: None,
            });
        }
        found
    }

    fn take_outputs(&mut self, trace: &Value, units: &[Value], places: &[Place]) {
        let mut outputs = vec![String::new(); self.list.len()];
        for event in trace["history"].as_array().into_iter().flatten() {
            let (true, Some(text)) = (event["kind"] == "Output", event["text"].as_str()) else {
                continue;
            };
            let by_node = event["u"].as_u64().zip(event["n"].as_u64()).and_then(|(unit, node)| {
                let nodes = units.get(unit as usize)?["nodes"].as_array()?;
                let mut node = node as usize;
                loop {
                    let is_it = |p: &Place| p.unit == unit as usize && p.node == node;
                    if let Some(at) = places.iter().position(is_it) {
                        return Some(at);
                    }
                    // Up to the command it is a part of. A parent comes before its children.
                    node = parent(nodes.get(node)?).filter(|p| *p < node)?;
                }
            });
            // What a function printed belongs to the command that ran then.
            let at = by_node.or_else(|| {
                let now = millis(&event["t_ns"])?;
                self.list.iter().rposition(|c| c.from_ms.is_some_and(|from| from <= now))
            });
            match at {
                Some(at) => outputs[at].push_str(text),
                None => self.outputs_known = false,
            }
        }
        for (command, output) in self.list.iter_mut().zip(outputs) {
            command.output = clip_result(ToolKind::Bash, strip_ansi(&output).trim_end());
        }
    }
}

fn parent(node: &Value) -> Option<usize> {
    node["p"].as_u64().map(|p| p as usize)
}

fn millis(ns: &Value) -> Option<i64> {
    ns.as_i64().map(|ns| ns / 1_000_000)
}

/// The commands of one unit by their nodes, or none if it doesn't fit the script.
fn read_unit(script: &str, start: usize, unit: &Value) -> Option<Vec<(usize, Command)>> {
    let nodes = unit["nodes"].as_array()?;
    let span = |node: &Value| Some((node["lo"].as_u64()? as usize, node["hi"].as_u64()? as usize));
    // Each statement, or each part of one joined by `&&` and `||`.
    let mut shown: Vec<(usize, usize, usize)> = Vec::new();
    for (root, statement) in nodes.iter().enumerate() {
        if parent(statement).is_some() || matches!(statement["k"].as_str(), Some("word" | "assign")) {
            continue;
        }
        let (mut lo, hi) = span(statement)?;
        let is_part = |node: &Value| parent(node) == Some(root) && node["k"] != "word";
        let parts: Vec<usize> = (root + 1..nodes.len()).filter(|at| is_part(&nodes[*at])).collect();
        if statement["k"] == "and_or" && parts.len() > 1 {
            for part in parts {
                let (_, end) = span(&nodes[part])?;
                shown.push((part, lo, end));
                lo = end;
            }
        } else {
            shown.push((root, lo, hi));
        }
    }

    let end = unit["bytes"].as_u64().map_or(script.len(), |bytes| start + bytes as usize).min(script.len());
    let mut found = Vec::new();
    for (at, &(node, lo, hi)) in shown.iter().enumerate() {
        let mut text = script.get(start + lo..start + hi)?;
        if text.contains("<<") {
            // What it is given to read stands behind it.
            let next = shown.get(at + 1).map_or(end, |next| start + next.1);
            text = script.get(start + lo..next.max(start + hi))?.trim_end_matches([';', '\n', ' ']);
        }
        let (mut from, mut to, mut exit_code) = (None::<i64>, None::<i64>, None);
        for (inner, part) in nodes.iter().enumerate().skip(node) {
            let mut up = inner;
            while up > node && let Some(next) = parent(&nodes[up]).filter(|p| *p < up) {
                up = next;
            }
            if up != node {
                continue;
            }
            from = from.into_iter().chain(millis(&part["at"])).min();
            to = to.into_iter().chain(millis(&part["end_ns"])).max();
            exit_code = part["st"].as_i64().or(exit_code);
        }
        let state = match nodes[node]["state"].as_str()? {
            "running" => CommandState::Running,
            "ok" => CommandState::Done,
            "fail" => CommandState::Failed,
            "skipped" => CommandState::Skipped,
            _ => CommandState::Pending,
        };
        let command = Command {
            text: text.trim().to_string(),
            state,
            exit_code: exit_code.filter(|_| state == CommandState::Failed),
            from_ms: from,
            to_ms: to.filter(|_| state != CommandState::Running),
            output: None,
        };
        found.push((node, command));
    }
    Some(found)
}

/// Where omp's extension tells of what goes on.
pub(crate) fn live_dir() -> PathBuf {
    karas_config_dir().join("live")
}

/// What the extension calls the file about this.
pub(super) fn file_name(id: &str) -> String {
    let safe = |c: char| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') { c } else { '_' };
    format!("{}.json", id.chars().map(safe).collect::<String>())
}

/// How far these shell calls are, for those that omp's extension tells of.
pub fn running_commands(calls: &[String]) -> HashMap<String, Commands> {
    let dir = live_dir();
    let read = |call: &String| {
        let text = fs::read(dir.join(file_name(call))).ok()?;
        let commands = Commands::read(&serde_json::from_slice(&text).ok()?);
        (!commands.list.is_empty()).then(|| (call.clone(), commands))
    };
    calls.iter().filter_map(read).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn each_command_has_its_state_and_output() {
        // As omp 19 records it. `é` is there because its offsets count bytes.
        let script = "echo é && false || greet; ls | wc -l\ncat <<X; exit\nhi\nX";
        let simple = |lo: u32, hi: u32, p: u32, state: &str, at: Option<u64>, st: u32| {
            json!({ "k": "simple", "lo": lo, "hi": hi, "p": p, "state": state, "at": at, "st": st,
                "end_ns": at.map(|at| at + 5_000_000) })
        };
        let node = |k: &str, lo: u32, hi: u32, p: Option<u32>, state: &str| {
            json!({ "k": k, "lo": lo, "hi": hi, "p": p, "state": state })
        };
        let printed = |t: u64, u: u32, n: Option<u32>, text: &str| {
            json!({ "kind": "Output", "t_ns": t, "u": u, "n": n, "text": text })
        };
        let first = json!([
            node("and_or", 0, 25, None, "ok"),
            node("pipeline", 0, 7, Some(0), "ok"),
            simple(0, 7, 1, "ok", Some(1_000_000), 0),
            node("pipeline", 11, 16, Some(0), "fail"),
            simple(11, 16, 3, "fail", Some(7_000_000), 1),
            node("pipeline", 20, 25, Some(0), "ok"),
            simple(20, 25, 5, "ok", Some(20_000_000), 0),
            node("word", 20, 25, Some(6), "skipped"),
            node("and_or", 27, 37, None, "ok"),
            node("pipeline", 27, 37, Some(8), "ok"),
            simple(27, 29, 9, "ok", Some(40_000_000), 0),
            simple(32, 37, 9, "ok", Some(42_000_000), 0),
        ]);
        let second = json!([
            node("and_or", 0, 7, None, "running"),
            simple(0, 7, 0, "running", Some(60_000_000), 0),
            node("and_or", 9, 13, None, "pending"),
        ]);
        let trace = json!({
            "script": script,
            "units": [
                { "at": 0, "bytes": 38, "nodes": first },
                { "nodes": [node("simple", 0, 4, None, "ok")], "source": "echo hello" },
                { "at": 38, "bytes": 18, "nodes": second },
            ],
            "history": [
                printed(2_000_000, 0, Some(2), "\u{1b}[1mé\u{1b}[0m\n"),
                printed(21_000_000, 1, Some(0), "hello\n"),
                printed(43_000_000, 0, Some(11), "4\n"),
            ],
        });
        let commands = Commands::read(&trace);
        assert!(commands.outputs_known);
        let told: Vec<_> = commands
            .list
            .iter()
            .map(|c| (c.text.as_str(), c.state, c.exit_code, c.from_ms, c.to_ms, c.output.as_deref()))
            .collect();
        use CommandState::*;
        assert_eq!(
            told,
            [
                ("echo é", Done, None, Some(1), Some(6), Some("é")),
                ("&& false", Failed, Some(1), Some(7), Some(12), None),
                ("|| greet", Done, None, Some(20), Some(25), Some("hello")),
                ("ls | wc -l", Done, None, Some(40), Some(47), Some("4")),
                ("cat <<X", Running, None, Some(60), None, None),
                ("exit", Pending, None, None, None, None),
            ]
        );

        let mut early = trace.clone();
        early["units"].as_array_mut().unwrap().truncate(1);
        early["history"] = json!([]);
        let rest = Commands::read(&early).list.pop().unwrap();
        assert_eq!((rest.text.as_str(), rest.state), ("cat <<X; exit\nhi\nX", Pending));

        let mut cut = trace.clone();
        cut["historyTruncated"] = json!(true);
        assert!(!Commands::read(&cut).outputs_known);
        cut["script"] = json!("ls");
        assert_eq!(Commands::read(&cut), Commands::default(), "it isn't about this script");
        assert_eq!(Commands::read(&Value::Null), Commands::default());
    }
}
