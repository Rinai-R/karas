// Written by Karas, which replaces it. Tells Karas how far the commands of a running `bash` are:
// omp only writes that to its session once all of them are done.
import fs from "node:fs";
import path from "node:path";

const dir = "DIR";
const EVERY_MS = 100;
const OUTPUT_CHARS = 64 * 1024;
const DAY_MS = 24 * 3600 * 1000;

const fileOf = (call) => path.join(dir, `${call.replace(/[^\w-]/g, "_")}.json`);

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
	const write = () => {
		timer = undefined;
		for (const [call, trace] of waiting) {
			attempt(() => {
				const file = fileOf(call);
				const next = `${file}.${process.pid}`;
				files.add(file);
				fs.writeFileSync(next, JSON.stringify(told(trace)), { mode: 0o600 });
				fs.renameSync(next, file);
			});
		}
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
	pi.on("session_shutdown", () => {
		clearTimeout(timer);
		for (const file of [...files]) forget(file);
	});
}
