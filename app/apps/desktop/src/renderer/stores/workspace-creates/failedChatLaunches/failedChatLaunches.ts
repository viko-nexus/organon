import { acpHarnessForPreset } from "@organon/chat/core";
import type { ChatPaneData } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/types";

interface Launch {
	agent: string;
	prompt: string;
	attachmentIds?: string[];
	model?: string;
	effort?: string;
	mode?: string;
	surface?: "terminal" | "chat";
}

type LaunchResult =
	| { ok: true }
	| { ok: false; error: string; notStarted?: true };

export interface FailedChatLaunches {
	/** Surely not started: opened as chats that start themselves, the prompt kept. */
	retry: ChatPaneData[];
	/** Maybe running, with attachments, or not a chat this app opens: nothing starts again. */
	notices: Array<{ prompt: string; error: string; confirmed: boolean }>;
}

/** The chat launches of a create that failed. A result is the launch's of the same index. */
export function failedChatLaunches({
	launches,
	results,
	configs,
}: {
	launches: readonly Launch[];
	results: readonly LaunchResult[];
	configs: ReadonlyArray<{ id: string; presetId: string }>;
}): FailedChatLaunches {
	const failed: FailedChatLaunches = { retry: [], notices: [] };
	for (const [index, launch] of launches.entries()) {
		const result = results[index];
		if (launch.surface !== "chat" || !result || result.ok) continue;
		const config = configs.find((entry) => entry.id === launch.agent);
		const agent = config
			? { id: config.presetId, configId: config.id }
			: { id: launch.agent };
		// A pane keeps only the prompt, not the attachments.
		const retryable =
			result.notStarted &&
			!launch.attachmentIds?.length &&
			acpHarnessForPreset(agent.id);
		if (!retryable) {
			failed.notices.push({
				prompt: launch.prompt,
				error: result.error,
				confirmed: Boolean(result.notStarted),
			});
			continue;
		}
		failed.retry.push({
			terminalId: crypto.randomUUID(),
			sessionId: null,
			agent,
			...(launch.prompt ? { pendingPrompt: launch.prompt } : {}),
			...(launch.model ? { chatModelId: launch.model } : {}),
			...(launch.effort ? { chatEffortId: launch.effort } : {}),
			...(launch.mode ? { chatModeId: launch.mode } : {}),
		});
	}
	return failed;
}
