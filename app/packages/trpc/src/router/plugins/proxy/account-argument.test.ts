import { describe, expect, test } from "bun:test";
import type { Tool } from "@modelcontextprotocol/sdk/types.js";
import {
	accountArgName,
	accountInstructions,
	accountLabel,
	chooseAccount,
	withAccountArgument,
	withoutStaleAccountArgument,
} from "./account-argument";

const accounts = [
	{ connectionId: "id-work", userLabel: "work" },
	{ connectionId: "id-personal", userLabel: "satya@gmail.com" },
];

function everywhere(
	tools: readonly Tool[],
	refs: readonly { connectionId: string }[] = accounts,
): Map<string, typeof accounts> {
	return new Map(tools.map((t) => [t.name, refs as typeof accounts]));
}

function tool(overrides: Partial<Tool> = {}): Tool {
	return {
		name: "send_email",
		description: "Sends a new email immediately",
		inputSchema: {
			type: "object",
			properties: { body: { type: "string" } },
			required: ["body"],
		},
		...overrides,
	} as Tool;
}

describe("accountLabel", () => {
	test("is the provider's label, or the id when there is none", () => {
		expect(accountLabel(accounts[1])).toBe("satya@gmail.com");
		expect(accountLabel({ connectionId: "id-bare" })).toBe("id-bare");
	});

	test("joins both labels, so two accounts of one person stay distinct", () => {
		const first = accountLabel({
			connectionId: "a",
			userLabel: "Harshith",
			accountLabel: "harshith@tegon.ai",
		});
		const second = accountLabel({
			connectionId: "b",
			userLabel: "Harshith",
			accountLabel: "harshith@superset.sh",
		});

		expect(first).toBe("Harshith · harshith@tegon.ai");
		expect(second).toBe("Harshith · harshith@superset.sh");
		expect(first).not.toBe(second);
	});

	test("does not say the same word twice when a provider repeats it", () => {
		expect(
			accountLabel({
				connectionId: "a",
				userLabel: "me@gmail.com",
				accountLabel: "me@gmail.com",
			}),
		).toBe("me@gmail.com");
	});
});

describe("accountArgName", () => {
	test("is organon_account when nothing upstream claims it", () => {
		expect(accountArgName([tool()])).toBe("organon_account");
	});

	test("falls back when a vendor tool already has that property", () => {
		const colliding = tool({
			inputSchema: {
				type: "object",
				properties: { organon_account: { type: "string" } },
			},
		});
		expect(accountArgName([colliding])).toBe("organon_account_id");
	});

	test("picks a numbered name when a vendor owns both", () => {
		const both: Tool = {
			name: "both",
			inputSchema: {
				type: "object",
				properties: {
					organon_account: { type: "string" },
					organon_account_id: { type: "string" },
				},
			},
		};
		expect(accountArgName([both])).toBe("organon_account_2");
	});

	test("is chosen once for the whole server, not per tool", () => {
		const colliding = tool({
			name: "other",
			inputSchema: {
				type: "object",
				properties: { organon_account: { type: "string" } },
			},
		});
		expect(accountArgName([tool(), colliding])).toBe("organon_account_id");
	});
});

describe("withAccountArgument", () => {
	test("adds a required enum of the account ids and keeps the rest", () => {
		const [injected] = withAccountArgument(
			[tool()],
			everywhere([tool()]),
			"organon_account",
		);
		const properties = injected.inputSchema.properties as Record<
			string,
			Record<string, unknown>
		>;

		expect(properties.organon_account.enum).toEqual(["id-work", "id-personal"]);
		expect(properties.body).toEqual({ type: "string" });
		expect(injected.inputSchema.required).toEqual(["body", "organon_account"]);
	});

	test("names each account in the description so its label can be matched", () => {
		const [injected] = withAccountArgument(
			[tool()],
			everywhere([tool()]),
			"organon_account",
		);
		const description = (
			injected.inputSchema.properties as Record<string, { description: string }>
		).organon_account.description;

		expect(description).toContain("id-work (work)");
		expect(description).toContain("id-personal (satya@gmail.com)");
	});

	test("gives a tool with no properties block one", () => {
		const bare = tool({ inputSchema: { type: "object" } });
		const [injected] = withAccountArgument(
			[bare],
			everywhere([bare]),
			"organon_account",
		);

		expect(injected.inputSchema.properties).toHaveProperty("organon_account");
		expect(injected.inputSchema.required).toEqual(["organon_account"]);
	});

	test("preserves additionalProperties: false", () => {
		const strict = tool({
			inputSchema: {
				type: "object",
				properties: {},
				additionalProperties: false,
			},
		});
		const [injected] = withAccountArgument(
			[strict],
			everywhere([strict]),
			"organon_account",
		);

		expect(injected.inputSchema.additionalProperties).toBe(false);
		expect(injected.inputSchema.properties).toHaveProperty("organon_account");
	});

	test("offers a tool only to the accounts that have it", () => {
		const shared = tool();
		const exclusive = tool({ name: "admin_only" });
		const byTool = new Map([
			[shared.name, accounts],
			[exclusive.name, [accounts[1]]],
		]);

		const [first, second] = withAccountArgument(
			[shared, exclusive],
			byTool,
			"organon_account",
		);
		const enumOf = (t: Tool) =>
			(t.inputSchema.properties as Record<string, { enum: string[] }>)
				.organon_account.enum;

		expect(enumOf(first)).toEqual(["id-work", "id-personal"]);
		expect(enumOf(second)).toEqual(["id-personal"]);
	});

	test("leaves a tool alone when no account claims it", () => {
		const orphan = tool({ name: "orphan" });

		const [injected] = withAccountArgument(
			[orphan],
			new Map(),
			"organon_account",
		);

		expect(injected.inputSchema.properties).not.toHaveProperty(
			"organon_account",
		);
		expect(injected.inputSchema.required).toEqual(["body"]);
	});

	test("does not add the argument twice when required already lists it", () => {
		const once = withAccountArgument(
			[tool()],
			everywhere([tool()]),
			"organon_account",
		);
		const twice = withAccountArgument(
			once,
			everywhere(once),
			"organon_account",
		);

		expect(twice[0].inputSchema.required).toEqual(["body", "organon_account"]);
	});
});

describe("accountInstructions", () => {
	test("counts the accounts and lists their ids", () => {
		const text = accountInstructions("google", accounts);

		expect(text).toContain("google is connected to 2 accounts");
		expect(text).not.toContain("organon_account");
		expect(text).toContain("work — id-work");
	});
});

describe("chooseAccount", () => {
	test("accepts an id and strips the argument from what is forwarded", () => {
		const choice = chooseAccount(
			"google",
			accounts,
			{
				organon_account: "id-personal",
				body: "hello",
			},
			"organon_account",
		);

		expect(choice).toEqual({
			ok: true,
			connectionId: "id-personal",
			rest: { body: "hello" },
		});
	});

	test('accepts the label, so a model writing "work" does not burn a turn', () => {
		const choice = chooseAccount(
			"google",
			accounts,
			{
				organon_account: "work",
			},
			"organon_account",
		);

		expect(choice).toMatchObject({ ok: true, connectionId: "id-work" });
	});

	test("accepts the provider label too", () => {
		const choice = chooseAccount(
			"google",
			accounts,
			{
				organon_account: "satya@gmail.com",
			},
			"organon_account",
		);

		expect(choice).toMatchObject({ ok: true, connectionId: "id-personal" });
	});

	test("reads the fallback name when that is the one advertised", () => {
		const choice = chooseAccount(
			"google",
			accounts,
			{ organon_account_id: "id-work", to: "a@example.com" },
			"organon_account_id",
		);

		expect(choice).toEqual({
			ok: true,
			connectionId: "id-work",
			rest: { to: "a@example.com" },
		});
	});

	test("a missing argument lists the choices", () => {
		const choice = chooseAccount(
			"google",
			accounts,
			{ body: "hello" },
			"organon_account",
		);

		expect(choice.ok).toBe(false);
		if (choice.ok) return;
		expect(choice.message).toContain("2 connected accounts");
		expect(choice.message).toContain("id-work (work)");
		expect(choice.message).toContain("pass organon_account");
	});

	test("an unknown id lists the choices rather than guessing", () => {
		const choice = chooseAccount(
			"google",
			accounts,
			{
				organon_account: "id-nope",
			},
			"organon_account",
		);

		expect(choice.ok).toBe(false);
		if (choice.ok) return;
		expect(choice.message).toContain("is not a connected google account");
		expect(choice.message).toContain("id-personal");
	});

	test("an empty string is a missing argument, not an unknown account", () => {
		const choice = chooseAccount(
			"google",
			accounts,
			{
				organon_account: "",
			},
			"organon_account",
		);

		expect(choice.ok).toBe(false);
		if (choice.ok) return;
		expect(choice.message).toContain("pass organon_account");
	});
});

describe("chooseAccount with a vendor-owned organon_account", () => {
	test("only the advertised name is read and the vendor's argument is forwarded", () => {
		const choice = chooseAccount(
			"google",
			accounts,
			{
				organon_account: "ACC-123",
				organon_account_id: "id-work",
				body: "hi",
			},
			"organon_account_id",
		);

		expect(choice).toEqual({
			ok: true,
			connectionId: "id-work",
			rest: { organon_account: "ACC-123", body: "hi" },
		});
	});
});

describe("chooseAccount with two accounts sharing a label", () => {
	const twins = [
		{ connectionId: "id-a", userLabel: "Harshith" },
		{ connectionId: "id-b", userLabel: "Harshith" },
	];

	test("an ambiguous label is refused rather than bound to either", () => {
		const choice = chooseAccount(
			"slack",
			twins,
			{
				organon_account: "harshith",
			},
			"organon_account",
		);

		expect(choice.ok).toBe(false);
		if (choice.ok) return;
		expect(choice.message).toContain("matches 2 slack accounts");
		expect(choice.message).toContain("id-a");
		expect(choice.message).toContain("id-b");
	});

	test("the id still resolves exactly one of them", () => {
		expect(
			chooseAccount(
				"slack",
				twins,
				{ organon_account: "id-b" },
				"organon_account",
			),
		).toEqual({ ok: true, connectionId: "id-b", rest: {} });
	});
});

describe("withoutStaleAccountArgument", () => {
	test("strips the argument when it names the only account", () => {
		expect(
			withoutStaleAccountArgument(
				{
					organon_account: "9fc31e2d-a7f0-4c0a-88e7-4af0dbf3f079",
					body: "hi",
				},
				["9fc31e2d-a7f0-4c0a-88e7-4af0dbf3f079"],
				new Set(),
			),
		).toEqual({ ok: true, args: { body: "hi" } });
	});

	test("refuses an id that is no longer connected", () => {
		const checked = withoutStaleAccountArgument(
			{ organon_account: "11111111-2222-4333-8444-555555555555" },
			["9fc31e2d-a7f0-4c0a-88e7-4af0dbf3f079"],
			new Set(),
		);

		expect(checked.ok).toBe(false);
		if (checked.ok) return;
		expect(checked.message).toContain("retry without organon_account");
	});

	test("refuses a stale label instead of running under the remaining account", () => {
		const checked = withoutStaleAccountArgument(
			{ organon_account: "work", body: "hi" },
			["9fc31e2d-a7f0-4c0a-88e7-4af0dbf3f079"],
			new Set(),
		);

		expect(checked.ok).toBe(false);
	});

	test("accepts the remaining account's own label", () => {
		expect(
			withoutStaleAccountArgument(
				{ organon_account: "Work", body: "hi" },
				["9fc31e2d-a7f0-4c0a-88e7-4af0dbf3f079", "work"],
				new Set(),
			),
		).toEqual({ ok: true, args: { body: "hi" } });
	});

	test("leaves a value alone when the called tool declares that property", () => {
		expect(
			withoutStaleAccountArgument(
				{ organon_account: "ACC-123", body: "hi" },
				["9fc31e2d-a7f0-4c0a-88e7-4af0dbf3f079"],
				new Set(["organon_account"]),
			),
		).toEqual({
			ok: true,
			args: { organon_account: "ACC-123", body: "hi" },
		});
	});
});
