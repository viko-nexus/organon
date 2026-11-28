import type { BackgroundTask } from "@organon/chat/protocol";
import { agentStatusFromEvent } from "@organon/shared/agent-status";
import type { PaneStatus } from "shared/tabs-types";

/**
 * Derive a terminal agent's UI status from its host binding. `permission` is
 * deliberately not seen-gated — it's a live blocking state that must show
 * until the agent resolves it. An agent whose turn ended but that still runs
 * a subagent or a background process is `working`.
 */
export function deriveTerminalAgentStatus({
	lastEventType,
	lastEventAt,
	lastSeenAt,
	backgroundTasks,
	subagents,
}: {
	lastEventType: string;
	lastEventAt: number;
	lastSeenAt: number | undefined;
	backgroundTasks?: readonly BackgroundTask[];
	subagents?: readonly unknown[];
}): PaneStatus {
	const status = agentStatusFromEvent(lastEventType);
	if (status === "review" && lastEventAt > (lastSeenAt ?? 0)) return "review";
	if (status && status !== "review") return status;
	const busy =
		(subagents?.length ?? 0) > 0 ||
		(backgroundTasks ?? []).some(
			(task) =>
				task.kind !== "subagent" ||
				task.subagentStatus === undefined ||
				task.subagentStatus === "running",
		);
	return busy ? "working" : "idle";
}
