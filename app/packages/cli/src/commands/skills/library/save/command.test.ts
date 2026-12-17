import { beforeEach, describe, expect, test } from "bun:test";
import { resolve } from "node:path";
import { withLocalHostService } from "../../../../lib/host/test-helpers";
import saveSkill from "./command";

let installed: unknown[] = [];
let saved: unknown;
let agentHas: { slug: string; revision: number | null; enabled: boolean }[] =
	[];
let refuses = false;

withLocalHostService("org-1", {
	"skillLibrary.saveFolder": (input) => {
		saved = input;
		return { slug: "notes", revision: 3, path: "/library/notes/3" };
	},
	"agentProfiles.listSkills": () => ({
		skills: agentHas,
		limit: 32,
	}),
	"agentProfiles.installSkill": (input) => {
		if (refuses) throw new Error("notes was changed by hand.");
		installed.push(input);
		return { skills: [], limit: 32 };
	},
});

const save = (options: Record<string, unknown>) =>
	saveSkill.run({
		ctx: { config: { organizationId: "org-1" }, bearer: "bearer" } as never,
		args: {} as never,
		options: { path: "notes", ...options } as never,
		signal: new AbortController().signal,
	}) as Promise<{ data: { installed: boolean; enabled: boolean } }>;

beforeEach(() => {
	installed = [];
	agentHas = [];
	refuses = false;
});

describe("skills library save", () => {
	test("a new skill goes to the agent of the chat", async () => {
		expect((await save({ agent: "dev" })).data.installed).toBe(true);
		expect(saved).toEqual({ path: resolve("notes"), expectedRevision: 0 });
		expect(installed).toEqual([{ id: "dev", path: "/library/notes/3" }]);
	});

	test("without an agent it is only saved", async () => {
		expect((await save({ agent: "" })).data.installed).toBe(false);
		expect(installed).toEqual([]);
	});

	test("a revision reaches only an agent that has the skill", async () => {
		expect((await save({ agent: "dev", revise: 2 })).data.installed).toBe(
			false,
		);
		expect(saved).toMatchObject({ expectedRevision: 2 });
		agentHas = [{ slug: "notes", revision: 2, enabled: true }];
		expect((await save({ agent: "dev", revise: 2 })).data.installed).toBe(true);
		expect(installed).toHaveLength(1);
		agentHas = [{ slug: "notes", revision: 2, enabled: false }];
		expect((await save({ agent: "dev", revise: 2 })).data.enabled).toBe(false);
	});

	test("a skill of that name from elsewhere is not replaced", async () => {
		agentHas = [{ slug: "notes", revision: null, enabled: true }];
		await expect(save({ agent: "dev" })).rejects.toThrow(
			"It has another notes",
		);
		expect(installed).toEqual([]);
	});

	test("a refused install says the skill is saved", async () => {
		refuses = true;
		await expect(save({ agent: "dev" })).rejects.toThrow(
			"Saved notes as revision 3, but agent dev did not get it: notes was changed by hand.",
		);
	});
});
