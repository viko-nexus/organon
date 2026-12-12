import { describe, expect, test } from "bun:test";
import type { HostServiceContext } from "../../../types";
import { createCallerFactory } from "../../index";
import { agentProfilesRouter } from "./agent-profiles";

const caller = createCallerFactory(agentProfilesRouter)({
	isAuthenticated: true,
} as unknown as HostServiceContext);

describe("agentProfiles without the Rust host", () => {
	test("a valid call says the Rust host is off", async () => {
		await expect(caller.create({ name: "Coder" })).rejects.toMatchObject({
			code: "NOT_IMPLEMENTED",
		});
	});

	test("input past OpenBot's limits is refused before that", async () => {
		await expect(caller.create({ name: "x".repeat(81) })).rejects.toMatchObject(
			{ code: "BAD_REQUEST" },
		);
		const order = Array.from({ length: 9 }, () => ({
			provider: "codex",
			model: "gpt-5",
		}));
		await expect(
			caller.seedDefault({ backupModels: { automatic: true, order } }),
		).rejects.toMatchObject({ code: "BAD_REQUEST" });
	});
});
