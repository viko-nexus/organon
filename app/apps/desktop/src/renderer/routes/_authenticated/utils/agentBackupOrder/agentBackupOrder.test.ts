import { describe, expect, test } from "bun:test";
import type { AgentProfile } from "renderer/routes/_authenticated/hooks/useAgentProfiles";
import {
	agentBackupKeys,
	backupItemFromKey,
	backupItemKey,
	chatBackups,
	defaultBackups,
} from "./agentBackupOrder";

const agent = (
	id: string,
	backupModels: AgentProfile["backupModels"],
): AgentProfile => ({ id, backupModels }) as AgentProfile;

describe("agentBackupOrder", () => {
	test("provider list keys survive a round trip", () => {
		for (const key of [
			"codex",
			"claude:",
			"claude:/Users/x/.claude-work",
			"9router",
			"9router:cc/claude-opus-4-8",
			"agy",
		]) {
			expect(backupItemKey(backupItemFromKey(key))).toBe(key);
		}
	});

	test("no account the agent store refuses: the system login is named, not empty", () => {
		expect(backupItemFromKey("claude:").providerAccountId).toBe("system-login");
		expect(backupItemFromKey("codex").providerAccountId).toBeNull();
	});

	test("keys keep the stored order; none means the provider list decides", () => {
		expect(
			agentBackupKeys({
				automatic: true,
				order: [
					{ provider: "codex", model: "default" },
					{ provider: "9router", model: "cc/x" },
				],
			}),
		).toEqual(["codex", "9router:cc/x"]);
		expect(agentBackupKeys(null)).toBeNull();
		expect(agentBackupKeys({ automatic: false, order: [] })).toBeNull();
	});

	test("the saved list becomes the default agent's backups, and one turned off moves no chat", () => {
		const order = Array.from({ length: 9 }, (_, at) => `claude:/${at}`);
		const seeded = defaultBackups({ enabled: true, order });
		expect(seeded.automatic).toBe(true);
		expect(seeded.order.map(backupItemKey)).toEqual(order.slice(0, 8));
		expect(defaultBackups({ enabled: false, order }).order).toEqual([]);
		expect(defaultBackups().order).toHaveLength(4);
	});

	test("a chat moves along its agent's backups, else the default agent's", () => {
		const claude = defaultBackups({ enabled: true, order: ["claude"] });
		const codex = defaultBackups({ enabled: true, order: ["codex"] });
		const shared = agent("default", { ...claude, automatic: false });
		const agents = [shared, agent("own", codex), agent("none", null)];
		const base = { enabled: true, order: ["claude"] };
		expect(chatBackups(agents, undefined)).toEqual({
			own: null,
			base,
			asks: true,
		});
		expect(chatBackups(agents, "default").own).toBeNull();
		expect(chatBackups(agents, "own")).toEqual({
			own: ["codex"],
			base,
			asks: false,
		});
		expect(chatBackups(agents, "none")).toEqual({
			own: null,
			base,
			asks: true,
		});
		expect(chatBackups(agents, "gone").asks).toBe(true);
		const list = ["opencode", "pi", "codex", "9router:x"];
		const strict = {
			...agent("strict", defaultBackups({ enabled: true, order: list })),
			rules: { ask: ["WebFetch"], deny: [] },
		};
		expect(chatBackups([shared, strict], "strict").own).toEqual([
			"codex",
			"9router:x",
		]);
		const off = [agent("default", { automatic: true, order: [] })];
		expect(chatBackups(off, undefined).base?.enabled).toBe(false);
		expect(chatBackups(undefined, undefined)).toEqual({
			own: null,
			base: undefined,
			asks: false,
		});
	});
});
