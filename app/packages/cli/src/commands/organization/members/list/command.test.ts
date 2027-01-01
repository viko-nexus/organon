import { describe, expect, test } from "bun:test";
import listMembersCommand from "./command";

// The shape the local API's organization.listMembers answers.
const member = (id: string, name: string, email: string) => ({
	id: `member-${id}`,
	role: "owner",
	createdAt: new Date(0),
	userId: id,
	user: { id, name, email, image: null, deletionRequestedAt: null },
});

function invoke(options: { search?: string; limit: number }) {
	return listMembersCommand.run({
		ctx: {
			api: {
				organization: {
					listMembers: {
						query: async () => [
							member("u1", "Ada", "ada@example.test"),
							member("u2", "Bob", "bob@example.test"),
						],
					},
				},
			},
		} as never,
		args: {} as never,
		options: options as never,
		signal: new AbortController().signal,
	});
}

describe("organization members list", () => {
	test("flattens each member to the user's id, name, email and role", async () => {
		expect(await invoke({ limit: 50 })).toEqual([
			{
				id: "u1",
				name: "Ada",
				email: "ada@example.test",
				image: null,
				role: "owner",
			},
			{
				id: "u2",
				name: "Bob",
				email: "bob@example.test",
				image: null,
				role: "owner",
			},
		]);
	});

	test("filters by name or email, case-insensitive, and honours --limit", async () => {
		expect(await invoke({ search: "BOB", limit: 50 })).toMatchObject([
			{ id: "u2" },
		]);
		expect(await invoke({ search: "example", limit: 1 })).toMatchObject([
			{ id: "u1" },
		]);
	});
});
