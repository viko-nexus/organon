import { describe, expect, test } from "bun:test";
import { findConnectTarget } from "./connect";

const entry = (name: string, marketplace: string, installed: boolean) => ({
	name,
	marketplace,
	installed,
	connector: `${name}_mcp`,
});

const ledgerEntry = (name: string, marketplace: string) => ({
	name,
	marketplace,
	version: "1.0.0",
	installedAt: "then",
	enabled: true,
});

describe("findConnectTarget", () => {
	test("a plugin installed on the account needs no entry in this machine's ledger", () => {
		const catalog = [entry("autumn", "organon", true)];
		for (const marketplace of [undefined, "organon"]) {
			expect(findConnectTarget(catalog, [], "autumn", marketplace)).toEqual({
				marketplace: "organon",
				connector: "autumn_mcp",
			});
		}
	});

	test("a plugin only in this machine's ledger still resolves its connector", () => {
		expect(
			findConnectTarget(
				[entry("autumn", "organon", false)],
				[ledgerEntry("autumn", "organon")],
				"autumn",
			),
		).toEqual({ marketplace: "organon", connector: "autumn_mcp" });
	});

	test("a plugin installed nowhere is not a target", () => {
		expect(
			findConnectTarget([entry("autumn", "organon", false)], [], "autumn"),
		).toBeUndefined();
	});

	test("an install in two marketplaces must be named", () => {
		expect(() =>
			findConnectTarget(
				[entry("deploy", "organon", true), entry("deploy", "acme", true)],
				[],
				"deploy",
			),
		).toThrow('"deploy" is installed from organon, acme.');
	});

	test("a local install from a marketplace the account does not list must be named", () => {
		expect(() =>
			findConnectTarget(
				[entry("deploy", "organon", true)],
				[ledgerEntry("deploy", "acme")],
				"deploy",
			),
		).toThrow('"deploy" is installed from organon, acme.');
	});
});
