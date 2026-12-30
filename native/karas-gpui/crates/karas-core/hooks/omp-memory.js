// Written by Karas, which replaces it. Has the bot know its memory as it is at each message.
const karas = "KARAS";
const bot = "BOT";

export default function (pi) {
	// In the system prompt it is there once, and stays when the conversation is compacted.
	pi.on("before_agent_start", async (event, ctx) => {
		// Subagents run in the same terminal.
		if (ctx.agent?.kind === "sub" || event.reason === "revive") return;
		try {
			const { code, stdout } = await pi.exec(karas, ["memory", "brief", "--bot", bot], { timeout: 5000 });
			const brief = code === 0 ? stdout.trim() : "";
			if (brief) return { systemPrompt: [event.systemPrompt, brief].flat() };
		} catch {}
	});
}
