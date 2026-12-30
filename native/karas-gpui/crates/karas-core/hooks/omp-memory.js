// Written by Karas, which replaces it. Tells the bot its memory where Karas doesn't put it into a
// message: what is typed in the terminal, comes from other sessions, or was started with a task.
import fs from "node:fs";

const karas = "KARAS";
const bot = "BOT";
const last = "LAST";
const notices = { stale: "STALE", missing: "MISSING" };
const kind = "karas-memory";
const head = `<system-reminder>\n<${kind}`;
const tail = `\n</${kind}>\n</system-reminder>`;

const textOf = (content) =>
	typeof content === "string" ? content : (content ?? []).map((block) => block.text ?? "").join("\n");

// What the memory at the end of a message says of itself. Anywhere else, someone quotes it.
const carried = (text) => {
	const end = text.trimEnd();
	const at = end.endsWith(tail) ? end.lastIndexOf(head) : -1;
	return at < 0 ? undefined : end.slice(at + head.length).match(/^(?: version="(\w+)")?(?: state="(\w+)")?>/);
};

// The version this conversation still has, none after it was compacted.
const told = (ctx) => {
	for (const entry of ctx.sessionManager.getBranch().reverse()) {
		if (entry.type === "compaction" || entry.type === "reset_boundary") return;
		const own = entry.type === "custom_message" && entry.customType === kind;
		const content = own ? entry.content : entry.message?.role === "user" ? entry.message.content : undefined;
		const version = content && carried(textOf(content))?.[1];
		if (version) return version;
	}
};

const wrap = (attributes, text) => `${head}${attributes}>\n${text}${tail}`;

// Without an answer from Karas this can only go by what it left behind.
const fallback = (has) => {
	const failed = "Your memory couldn't be read just now: Karas didn't answer.";
	if (has) {
		return wrap(' state="stale"', `${failed} What you were told of it before stands, but may be outdated.`);
	}
	try {
		const { version, text } = JSON.parse(fs.readFileSync(last, "utf8"));
		const old = "This is what was read of it last, so it may be outdated.";
		return wrap(` version="${version}" state="stale"`, `${failed} ${old}\n\n${text}`);
	} catch {
		const none = "It never was before, so you are without it. Tell the user if that matters.";
		return wrap(' state="missing"', `${failed} ${none}`);
	}
};

export default function (pi) {
	const news = async (ctx) => {
		const has = told(ctx);
		let content;
		try {
			const args = ["memory", "news", "--bot", bot, ...(has ? ["--has", has] : [])];
			const { code, stdout } = await pi.exec(karas, args, { timeout: 8000 });
			content = code === 0 ? stdout.trim() : fallback(has);
		} catch {
			content = fallback(has);
		}
		const notice = notices[carried(content)?.[2]];
		if (notice) ctx.ui.notify(notice, "warning");
		return content && { customType: kind, content, display: false };
	};
	// Subagents run in the same terminal.
	const isMain = (event, ctx) => ctx.agent?.kind !== "sub" && event.reason !== "revive";
	pi.on("before_agent_start", async (event, ctx) => {
		if (!isMain(event, ctx) || carried(event.prompt)) return;
		const message = await news(ctx);
		if (message) return { message };
	});
	// What it was told is gone then, and it may go on without a new message.
	pi.on("session_compact", async (event, ctx) => {
		if (!isMain(event, ctx)) return;
		const message = await news(ctx);
		// A message from Karas may have brought it meanwhile.
		if (message && !told(ctx)) pi.sendMessage(message, { deliverAs: ctx.isIdle() ? "nextTurn" : "aside" });
	});
}
