import { describe, expect, test } from "bun:test";
import {
	type AgentView,
	createUnwatchedAgentReaper,
	UNWATCHED_AGENT_STOP_MS,
} from "./unwatchedAgents";

const MINUTE = 60_000;

function setup(agents: AgentView[], watched: Record<string, number> = {}) {
	const clock = { now: 0 };
	const stopped: string[] = [];
	const reaper = createUnwatchedAgentReaper({
		agents: () => agents,
		watchers: (sessionId) => watched[sessionId] ?? 0,
		stop: async (sessionId) => {
			stopped.push(sessionId);
		},
		now: () => clock.now,
	});
	return { reaper, stopped, clock, watched };
}

const idle = (sessionId: string): AgentView => ({
	sessionId,
	status: "idle",
	busy: false,
	queuedCount: 0,
	backgroundTasks: 0,
});

describe("unwatched agent reaper", () => {
	test("stops an idle agent no one has looked at for ten minutes", async () => {
		expect(UNWATCHED_AGENT_STOP_MS).toBe(10 * MINUTE);
		const { reaper, stopped, clock } = setup([idle("a")]);
		expect(await reaper.sweep()).toEqual([]);
		clock.now = 9 * MINUTE;
		expect(await reaper.sweep()).toEqual([]);
		clock.now = 10 * MINUTE;
		expect(await reaper.sweep()).toEqual(["a"]);
		expect(stopped).toEqual(["a"]);
	});

	test("keeps the agent of a chat that is open on screen", async () => {
		const { reaper, clock } = setup([idle("a")], { a: 1 });
		await reaper.sweep();
		clock.now = 60 * MINUTE;
		expect(await reaper.sweep()).toEqual([]);
	});

	test("starts counting again after the chat was looked at", async () => {
		const { reaper, clock, watched } = setup([idle("a")]);
		await reaper.sweep();
		clock.now = 8 * MINUTE;
		watched.a = 1;
		await reaper.sweep();
		watched.a = 0;
		clock.now = 9 * MINUTE;
		await reaper.sweep();
		clock.now = 18 * MINUTE;
		expect(await reaper.sweep()).toEqual([]);
		clock.now = 19 * MINUTE;
		expect(await reaper.sweep()).toEqual(["a"]);
	});

	test("never stops an agent that has work or is not resting", async () => {
		const agents: AgentView[] = [
			{ ...idle("running"), status: "running" },
			{ ...idle("asking"), status: "awaiting_input" },
			{ ...idle("starting"), status: "starting" },
			{ ...idle("busy"), busy: true },
			{ ...idle("queued"), queuedCount: 1 },
			{ ...idle("background"), backgroundTasks: 1 },
		];
		const { reaper, clock } = setup(agents);
		await reaper.sweep();
		clock.now = 60 * MINUTE;
		expect(await reaper.sweep()).toEqual([]);
	});

	test("forgets a chat whose agent is gone, and a failed stop is not fatal", async () => {
		const agents = [idle("a"), idle("b")];
		const clock = { now: 0 };
		const reaper = createUnwatchedAgentReaper({
			agents: () => agents,
			watchers: () => 0,
			stop: async (sessionId) => {
				if (sessionId === "a") throw new Error("already gone");
			},
			now: () => clock.now,
		});
		await reaper.sweep();
		clock.now = 10 * MINUTE;
		expect(await reaper.sweep()).toEqual(["b"]);
	});
});
