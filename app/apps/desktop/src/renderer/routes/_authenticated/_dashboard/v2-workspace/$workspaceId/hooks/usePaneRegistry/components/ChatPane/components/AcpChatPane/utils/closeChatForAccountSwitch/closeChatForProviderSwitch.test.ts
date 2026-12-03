import { expect, test } from "bun:test";
import { closeChatForAccountSwitch, closeChatForProviderSwitch } from "./closeChatForAccountSwitch";

test("same-provider account switching also closes before changing defaults", async () => {
	const steps: string[] = [];
	let failClose = true;
	const transport = {
		async respondToUsageLimit() {},
		async getQueue() { return { live: true, paused: true, prompts: [] }; },
		async closeSession() {
			steps.push("close");
			if (failClose) throw new Error("close failed");
		},
	};
	const setAccount = async () => { steps.push("account"); };
	await expect(closeChatForAccountSwitch({ transport, sessionId: "old", setAccount })).rejects.toThrow("close failed");
	expect(steps).toEqual(["close"]);
	failClose = false;
	await closeChatForAccountSwitch({ transport, sessionId: "old", setAccount });
	expect(steps).toEqual(["close", "close", "account"]);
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
	const setAccount = async () => { steps.push("account"); };
	await expect(closeChatForProviderSwitch({ transport, sessionId: "old", setAccount })).rejects.toThrow("close failed");
	expect(steps).toEqual(["close"]);
	failed = false;
	await closeChatForProviderSwitch({ transport, sessionId: "old", setAccount });
	expect(steps).toEqual(["close", "close", "account"]);
});
