import { describe, expect, test } from "bun:test";
// biome-ignore lint/style/noRestrictedImports: test file needs fs/path for source verification
import { readdirSync, readFileSync, statSync } from "node:fs";
// biome-ignore lint/style/noRestrictedImports: test file needs fs/path for source verification
import { join, relative } from "node:path";
import { useInviteMember } from "../../../hooks/useInviteMember";

const RENDERER = join(import.meta.dir, "../../../../..");

function sourceFiles(dir: string): string[] {
	return readdirSync(dir).flatMap((name) => {
		const path = join(dir, name);
		if (statSync(path).isDirectory()) return sourceFiles(path);
		return /\.(ts|tsx)$/.test(name) ? [path] : [];
	});
}

const sources = sourceFiles(RENDERER).map((path) => ({
	path: relative(RENDERER, path),
	text: readFileSync(path, "utf8"),
}));

describe("Invite member", () => {
	test("is not offered: the local API answers invitations with 404, and Organon has one member", () => {
		const offering = sources
			.filter(({ path }) => !/\.test\.tsx?$/.test(path))
			.filter(({ text }) =>
				/useInviteMemberDialogStore|organization\.inviteMember\b/.test(text),
			)
			.map(({ path }) => path);
		expect(offering).toEqual([]);
		// Every "Invite member" item shows only when this returns an action.
		expect(useInviteMember()).toBeUndefined();
	});
});
