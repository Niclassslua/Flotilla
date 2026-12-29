// Flotilla's Pi extension. Flotilla passes it with `--extension` to the one Pi
// process it launches; it never touches Pi's settings and does nothing without
// the two FLOTILLA_* variables.
//
// It appends one JSON object per line to FLOTILLA_HOOK_EVENT_FILE. Records say
// *that* something happened, never what was said: no prompts, replies, tool
// arguments, tool results or error texts. The reader is `hooks/pi.rs`.
import { appendFileSync } from "node:fs";

const VERSION = 1;

export default function flotilla(pi: any) {
	const eventFile = process.env.FLOTILLA_HOOK_EVENT_FILE;
	const launch = process.env.FLOTILLA_PI_LAUNCH_ID;
	if (!eventFile || !launch) return;

	// Set when a run ends in an error or is cancelled; `agent_settled` alone
	// does not say which.
	let stopReason: string | undefined;

	const short = (value: unknown, limit = 200) =>
		typeof value === "string" ? value.slice(0, limit) : undefined;

	const write = (event: string, ctx: any, fields: Record<string, unknown> = {}) => {
		try {
			const record = {
				flotilla_pi: VERSION,
				launch,
				event,
				session: short(ctx.sessionManager.getSessionId()),
				...fields,
			};
			// One write per line, so concurrent readers only ever see a partial tail.
			appendFileSync(eventFile, `${JSON.stringify(record)}\n`);
		} catch {
			// Reporting must never break the user's agent.
		}
	};

	// Everything Flotilla needs to name and reopen the conversation on screen.
	const identity = (ctx: any) => ({
		file: short(ctx.sessionManager.getSessionFile(), 4096),
		cwd: short(ctx.sessionManager.getCwd(), 4096),
		leaf: short(ctx.sessionManager.getLeafId()),
		model: ctx.model ? short(`${ctx.model.provider}/${ctx.model.id}`) : undefined,
		thinking: short(ctx.thinkingLevel ?? pi.getThinkingLevel?.()),
		idle: ctx.isIdle(),
	});

	pi.on("session_start", (event: any, ctx: any) => {
		stopReason = undefined;
		write("session_start", ctx, { reason: short(event.reason), ...identity(ctx) });
	});
	pi.on("resources_discover", (_event: any, ctx: any) => write("ready", ctx, { idle: ctx.isIdle() }));

	pi.on("agent_start", (_event: any, ctx: any) => {
		stopReason = undefined;
		write("agent_start", ctx, identity(ctx));
	});
	pi.on("message_end", (event: any) => {
		if (event.message?.role === "assistant") stopReason = event.message.stopReason;
	});
	pi.on("tool_execution_start", (event: any, ctx: any) =>
		write("tool_start", ctx, { tool: short(event.toolName) }));
	pi.on("tool_execution_end", (event: any, ctx: any) =>
		write("tool_end", ctx, { tool: short(event.toolName), error: event.isError === true }));
	pi.on("agent_settled", (event: any, ctx: any) => {
		const outcome = event.aborted || stopReason === "aborted" ? "aborted"
			: stopReason === "error" ? "error" : "completed";
		write("agent_settled", ctx, { outcome, ...identity(ctx) });
	});

	pi.on("ui_prompt_start", (event: any, ctx: any) =>
		write("ui_prompt_start", ctx, { kind: short(event.kind) }));
	pi.on("ui_prompt_end", (_event: any, ctx: any) =>
		write("ui_prompt_end", ctx, { idle: ctx.isIdle() }));

	pi.on("session_before_compact", (_event: any, ctx: any) => write("compact_start", ctx));
	pi.on("session_compact", (_event: any, ctx: any) => write("compact_end", ctx, identity(ctx)));
	pi.on("session_compact_failed", (_event: any, ctx: any) => write("compact_end", ctx, identity(ctx)));

	pi.on("model_select", (_event: any, ctx: any) => write("state", ctx, identity(ctx)));
	pi.on("thinking_level_select", (_event: any, ctx: any) => write("state", ctx, identity(ctx)));
	pi.on("session_tree", (_event: any, ctx: any) => write("state", ctx, identity(ctx)));
	pi.on("session_shutdown", (event: any, ctx: any) =>
		write("session_shutdown", ctx, { reason: short(event.reason) }));
}
