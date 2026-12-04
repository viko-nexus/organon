import { expect, test } from "bun:test";
import { preflightProviderSwitch } from "./preflightProviderSwitch";

test.each([
	"missing",
	"query failed",
])("%s destination preserves the old session and provider identity", async (failure) => {
	let closed = false;
	let identity = "claude";
	const installed = async () => {
		if (failure === "query failed") throw new Error("host unavailable");
		return { presetIds: ["claude", "codex"] };
	};
	try {
		await preflightProviderSwitch("opencode", "claude", installed);
		closed = true;
		identity = "opencode";
	} catch {}
	expect(closed).toBe(false);
	expect(identity).toBe("claude");
});

test("a verified destination may proceed and the current agent needs no destructive revalidation", async () => {
	await expect(
		preflightProviderSwitch("codex", "claude", async () => ({
			presetIds: ["codex"],
		})),
	).resolves.toBeUndefined();
	await expect(
		preflightProviderSwitch("claude", "claude", async () => {
			throw new Error("must not query");
		}),
	).resolves.toBeUndefined();
});
