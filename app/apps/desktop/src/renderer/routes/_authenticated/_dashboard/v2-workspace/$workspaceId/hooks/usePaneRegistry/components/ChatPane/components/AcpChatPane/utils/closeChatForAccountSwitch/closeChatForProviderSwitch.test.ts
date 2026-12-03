import { expect, test } from "bun:test";
import {
	closeChatForAccountSwitch,
	closeChatForProviderSwitch,
} from "./closeChatForAccountSwitch";

test("same-provider account switching also closes before changing defaults", async () => {
	const steps: string[] = [];
	let failClose = true;
	const transport = {
		async respondToUsageLimit() {},
		async getQueue() {
			return { live: true, paused: true, prompts: [] };
		},
		async closeSession() {
			steps.push("close");
			if (failClose) throw new Error("close failed");
		},
	};
	const setAccount = async () => {
		steps.push("account");
	};
	await expect(
		closeChatForAccountSwitch({ transport, sessionId: "old", setAccount }),
	).rejects.toThrow("close failed");
	expect(steps).toEqual(["close"]);
	failClose = false;
	await closeChatForAccountSwitch({ transport, sessionId: "old", setAccount });
	expect(steps).toEqual(["close", "close", "account"]);
});

test("queued prompts are retained before a post-close account failure", async () => {
	const queued = [[{ type: "text" as const, text: "keep this", hidden: true }]];
	let saved: unknown;
	await expect(
		closeChatForAccountSwitch({
			transport: {
				async respondToUsageLimit() {},
				async getQueue() {
					return {
						live: true,
						paused: true,
						prompts: queued.map((content, index) => ({
							itemId: `queued-${index}`,
							queuedAtMs: 0,
							content,
							fullContent: content,
						})),
					};
				},
				async closeSession() {},
			},
			sessionId: "old",
			onClosed: (prompts) => {
				saved = prompts;
			},
			setAccount: async () => {
				throw new Error("account failed");
			},
		}),
	).rejects.toThrow("account failed");
	expect(saved).toEqual(queued);
});

test("a retry after close skips commands requiring the dead live session", async () => {
	let live = true;
	let attempts = 0;
	const closed = {
		current: null as {
			sessionId: string;
			queued: import("@organon/chat/protocol").UserContent[][];
		} | null,
	};
	const transport = {
		async respondToUsageLimit() {
			if (!live) throw new Error("not live");
		},
		async getQueue() {
			return { live, paused: true, prompts: [] };
		},
		async closeSession() {
			live = false;
		},
	};
	const setAccount = async () => {
		if (++attempts === 1) throw new Error("account failed");
	};
	await expect(
		closeChatForAccountSwitch({
			transport,
			sessionId: "old",
			setAccount,
			closed,
		}),
	).rejects.toThrow("account failed");
	await expect(
		closeChatForAccountSwitch({
			transport,
			sessionId: "old",
			setAccount,
			closed,
		}),
	).resolves.toEqual([]);
	expect(attempts).toBe(2);
});

test("provider switch captures manual queue before close and retains it on account failure", async () => {
	const content = [{ type: "text" as const, text: "manual queued task" }];
	let retained: unknown;
	await expect(
		closeChatForProviderSwitch({
			transport: {
				async getQueue() {
					return {
						live: true,
						paused: true,
						prompts: [
							{ itemId: "q", queuedAtMs: 0, content, fullContent: content },
						],
					};
				},
				async closeSession() {},
			},
			sessionId: "old",
			onClosed: (queued) => {
				retained = queued;
			},
			setAccount: async () => {
				throw new Error("account failed");
			},
		}),
	).rejects.toThrow("account failed");
	expect(retained).toEqual([content]);
});

test("a failed close cannot change the default and a later switch can retry", async () => {
	let failed = true;
	const steps: string[] = [];
	const transport = {
		async closeSession() {
			steps.push("close");
			if (failed) throw new Error("close failed");
		},
	};
	const setAccount = async () => {
		steps.push("account");
	};
	await expect(
		closeChatForProviderSwitch({ transport, sessionId: "old", setAccount }),
	).rejects.toThrow("close failed");
	expect(steps).toEqual(["close"]);
	failed = false;
	await closeChatForProviderSwitch({ transport, sessionId: "old", setAccount });
	expect(steps).toEqual(["close", "close", "account"]);
});
