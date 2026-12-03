import { expect, test } from "bun:test";
import { closeChatForProviderSwitch } from "./closeChatForAccountSwitch";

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
