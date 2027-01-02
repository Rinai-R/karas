// Written by Karas, which replaces it. Tells Karas which session omp or pi is in, what there is of a
// message it writes, and how far the commands of omp's running `bash` are: either of these only
// gets into the session once all of it is done.
import fs from "node:fs";
import net from "node:net";
import path from "node:path";

const agent = "AGENT";
const dir = "DIR";
const EVERY_MS = 100;
const OUTPUT_CHARS = 64 * 1024;
const DAY_MS = 24 * 3600 * 1000;
// A long message is told less often, as all of it is told each time.
const everyFor = (chars) => Math.min(EVERY_MS + chars / 40, 500);
// The last message may only get into the session after the end of the turn.
const STORED_WITHIN_MS = 2000;

const fileOf = (call) => path.join(dir, `${call.replace(/[^\w-]/g, "_")}.json`);

// Sets labels of the terminal this runs in. Never fails, nor takes long.
function label(labels) {
	const { HC_TERMINAL_ID: terminal, HC_TERMINAL_SOCKET: at } = process.env;
	if (!terminal || !at) return Promise.resolve();
	return new Promise((done) => {
		const socket = net.createConnection(at);
		const end = () => {
			clearTimeout(limit);
			socket.destroy();
			done();
		};
		const limit = setTimeout(end, 1000);
		for (const event of ["error", "data", "close"]) socket.once(event, end);
		const params = { terminal, labels };
		socket.write(`${JSON.stringify({ jsonrpc: "2.0", id: 1, method: "terminal.label", params })}\n`);
	});
}

// Without the values the commands were given, which may be secret.
function told(trace) {
	const outputs = [];
	let room = OUTPUT_CHARS;
	const history = trace.history ?? [];
	for (let at = history.length - 1; at >= 0 && room > 0; at--) {
		const { kind, t_ns, u, n, text } = history[at];
		if (kind !== "Output" || typeof text !== "string") continue;
		outputs.push({ kind, t_ns, u, n, text: text.slice(-room) });
		room -= text.length;
	}
	return {
		script: trace.script,
		historyTruncated: trace.historyTruncated || room <= 0,
		history: outputs.reverse(),
		units: trace.units.map((unit) => ({
			at: unit.at,
			bytes: unit.bytes,
			nodes: unit.nodes.map(({ k, lo, hi, p, state, st, at, end_ns }) => ({ k, lo, hi, p, state, st, at, end_ns })),
		})),
	};
}

export default function (pi) {
	const waiting = new Map();
	const files = new Set();
	let timer;
	const attempt = (work) => {
		try {
			work();
		} catch {}
	};
	const put = (file, value) => {
		const next = `${file}.${process.pid}`;
		files.add(file);
		fs.writeFileSync(next, JSON.stringify(value), { mode: 0o600 });
		fs.renameSync(next, file);
	};
	const write = () => {
		timer = undefined;
		for (const [call, trace] of waiting) attempt(() => put(fileOf(call), told(trace)));
		waiting.clear();
	};
	const forget = (file) => {
		files.delete(file);
		attempt(() => fs.rmSync(file, { force: true }));
	};
	attempt(() => {
		fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
		// Left behind by an omp that was killed.
		for (const name of fs.readdirSync(dir)) {
			const file = path.join(dir, name);
			attempt(() => Date.now() - fs.statSync(file).mtimeMs > DAY_MS && fs.rmSync(file));
		}
	});
	pi.on("tool_execution_update", (event) => {
		const trace = event.partialResult?.details?.trace;
		if (event.toolName !== "bash" || !trace?.units) return;
		waiting.set(event.toolCallId, trace);
		timer ??= setTimeout(write, EVERY_MS);
	});
	pi.on("tool_execution_end", (event) => {
		waiting.delete(event.toolCallId);
		forget(fileOf(event.toolCallId));
	});

	let message;
	let saying;
	let ending;
	const sayFile = (ctx) => fileOf(`say-${ctx.sessionManager.getSessionId()}`);
	const say = (file) => {
		clearTimeout(saying);
		saying = undefined;
		if (!message) return;
		// The places of the other blocks count: a text is called after its own.
		const content = message.content.map(({ type, text }) => (type === "text" ? { type, text } : { type }));
		put(file, { timestamp: message.timestamp, content });
		message = undefined;
	};
	const hear = (event, ctx) => {
		// omp's subagents run in the same program.
		if (event.message?.role !== "assistant" || ctx.agent?.kind === "sub") return;
		if (!event.message.content?.some?.((block) => block.type === "text" && block.text)) return;
		clearTimeout(ending);
		message = event.message;
		const file = sayFile(ctx);
		if (event.type === "message_end") return say(file);
		const chars = message.content.reduce((sum, block) => sum + (block.text?.length ?? 0), 0);
		saying ??= setTimeout(() => attempt(() => say(file)), everyFor(chars));
	};
	pi.on("message_update", (event, ctx) => attempt(() => hear(event, ctx)));
	pi.on("message_end", (event, ctx) => attempt(() => hear(event, ctx)));

	let session = "";
	let labelled = Promise.resolve();
	const name = (id) => {
		if (id === session) return;
		session = id;
		// One after the other, so that the last one counts.
		// The process tells a label of now from one that was left behind, where nothing else does.
		const labels = { "karas.session": id && `${agent}:id:${id}`, "karas.session_pid": id && `${process.pid}` };
		labelled = labelled.then(() => label(labels));
	};
	const meet = (_event, ctx) =>
		attempt(() => {
			if (ctx.agent?.kind !== "sub") name(ctx.sessionManager.getSessionId());
		});
	for (const event of ["session_start", "session_switch", "session_branch"]) pi.on(event, meet);
	pi.on("agent_start", (event, ctx) => {
		meet(event, ctx);
		attempt(() => {
			if (ctx.agent?.kind === "sub") return;
			clearTimeout(ending);
			forget(sayFile(ctx));
			// Else omp has no file of a new session until its first answer is complete.
			ctx.sessionManager.ensureOnDisk?.()?.catch?.(() => {});
		});
	});
	pi.on("agent_end", (_event, ctx) =>
		attempt(() => {
			if (ctx.agent?.kind === "sub") return;
			const file = sayFile(ctx);
			clearTimeout(ending);
			ending = setTimeout(() => forget(file), STORED_WITHIN_MS);
			ending.unref?.();
		}),
	);
	pi.on("session_shutdown", async (event, ctx) => {
		clearTimeout(timer);
		clearTimeout(saying);
		clearTimeout(ending);
		for (const file of [...files]) forget(file);
		// pi also does this before another session or a reload. Another agent may be started here later.
		if (ctx.agent?.kind === "sub" || ["reload", "new", "resume", "fork"].includes(event.reason)) return;
		name("");
		await labelled;
	});
}
