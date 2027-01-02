import { describe, expect, test } from "bun:test";
import { accountIdentity, accountLabels } from "./account-labels";

const GOOGLE = {
	externalUserLabel: "satya@example.com",
	externalAccountLabel: "satya@example.com",
};

const LINEAR = {
	externalUserLabel: "satya@example.com",
	externalAccountLabel: "Organon",
};

describe("accountLabels", () => {
	test("a row with one label reads as one line, not the same line twice", () => {
		expect(accountLabels(GOOGLE, "Google")).toEqual({
			title: "satya@example.com",
			subtitle: null,
		});
	});

	test("keeps the account the person is in when it is not the title", () => {
		expect(accountLabels(LINEAR, "Linear")).toEqual({
			title: "satya@example.com",
			subtitle: "Organon",
		});
	});

	test("falls back to the account label when there is no user label", () => {
		expect(
			accountLabels({ externalAccountLabel: "Organon" }, "Linear"),
		).toEqual({ title: "Organon", subtitle: null });
	});

	test("names the connector when the provider sent no label at all", () => {
		expect(accountLabels({}, "Linear")).toEqual({
			title: "Linear account",
			subtitle: null,
		});
	});

	test("identity prefers the user over the account", () => {
		expect(accountIdentity(LINEAR)).toBe("satya@example.com");
	});
});
