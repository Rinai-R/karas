#!/usr/bin/env node
// Stands in for omp where the window is tried in CI: takes a line and answers it, in a session file
// like omp's. It loads the extension Karas gives omp, so that what that does is tried, too.
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { pathToFileURL } = require("node:url");

const args = process.argv.slice(2);
if (args[0] === "models") {
	console.log('{"models":[]}');
	process.exit();
}

const id = "0199f000-0000-7000-8000-000000000001";
const now = () => new Date().toISOString();
const below = path.relative(os.homedir(), process.cwd()).replace(/[/\\:]/g, "-");
const file = path.join(os.homedir(), ".omp/agent/sessions", `-${below}`, `2027-01-02T00-00-00_${id}.jsonl`);
const note = (entry) => fs.appendFileSync(file, `${JSON.stringify({ timestamp: now(), ...entry })}\n`);

const report = (state) => process.stdout.write(`\x1b]7501;state=${state}:app=omp\x1b\\`);
const heard = {};
const pi = { on: (event, then) => (heard[event] ??= []).push(then) };
const ctx = { agent: { kind: "main" }, sessionManager: { getSessionId: () => id } };
const tell = (event) => heard[event]?.forEach((then) => then({ type: event }, ctx));

const ANSWER = `The window works. 窗口能用了。

| System | Window |
|---|---|
| ${os.type()} | open |

\`\`\`rust
fn main() {
    println!("你好, {}", std::env::consts::OS);
}
\`\`\`

\`\`\`mermaid
flowchart LR
  A[Karas] --> B[herdr-core] --> C[会话]
\`\`\``;

function answer(text) {
	report("working");
	tell("agent_start");
	const message = (role, content) =>
		note({ type: "message", id: `${role}-${Date.now()}`, message: { role, content: [{ type: "text", text: content }] } });
	message("user", text);
	// Stays at work, so that the next message has to wait.
	if (text.includes("keep on")) return;
	setTimeout(() => {
		message("assistant", ANSWER);
		tell("agent_end");
		report("idle");
	}, 500);
}

async function main() {
	for (const [at, arg] of args.entries()) {
		if (arg === "-e" || arg === "--extension") (await import(pathToFileURL(args[at + 1]))).default(pi);
	}
	fs.mkdirSync(path.dirname(file), { recursive: true });
	fs.writeFileSync(file, `${JSON.stringify({ type: "session", version: 3, id, timestamp: now(), cwd: process.cwd() })}\n`);
	process.stdin.setRawMode(true);
	process.stdin.setEncoding("utf8");
	// Like omp, it is told where a paste begins and ends.
	process.stdout.write("\x1b[?2004homp (a stand-in)\r\n> ");
	let line = "";
	process.stdin.on("data", (data) => {
		line += data;
		if (line.includes("\x03")) process.exit();
		if (!line.endsWith("\r")) return;
		const text = line.replace(/\x1b\[20[01]~/g, "").trim();
		line = "";
		process.stdout.write(`${text}\r\n> `);
		if (text) answer(text);
	});
	tell("session_start");
	report("idle");
}
main();
