// Written by Karas, which replaces it. Tells the agent in passing what is new in its topics.
const karas = "KARAS";

export default function (pi) {
	const news = async (ctx, ...args) => {
		// Subagents run in the same terminal.
		if (ctx.agent?.kind === "sub") return "";
		try {
			const { code, stdout } = await pi.exec(karas, ["topic", "news", ...args], { timeout: 5000 });
			return code === 0 ? stdout.trim() : "";
		} catch {
			return "";
		}
	};
	pi.on("before_agent_start", async (_event, ctx) => {
		const content = await news(ctx, "--prompt");
		if (content) return { message: { customType: "karas-topics", content, display: false } };
	});
	pi.on("tool_result", async (_event, ctx) => {
		const additionalContext = await news(ctx);
		if (additionalContext) return { additionalContext };
	});
}
