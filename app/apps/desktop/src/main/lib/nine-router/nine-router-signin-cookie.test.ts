import { describe, expect, test } from "bun:test";
import { isDashboardSessionCookie } from "./nine-router-signin-cookie";

const now = 1_800_000_000_000;

describe("isDashboardSessionCookie", () => {
	test("takes the dashboard session cookie of the server's own host", () => {
		const cookie = {
			name: "auth_token",
			value: "jwt",
			domain: "9r.example.com",
			expirationDate: now / 1000 + 3600,
		};
		expect(
			isDashboardSessionCookie(cookie, "https://9r.example.com", now),
		).toBe(true);
		expect(
			isDashboardSessionCookie(
				{ ...cookie, domain: ".9r.example.com" },
				"https://9r.example.com",
				now,
			),
		).toBe(true);
	});

	test("ignores other cookies, other hosts and an expired session", () => {
		const cookie = {
			name: "auth_token",
			value: "jwt",
			domain: "9r.example.com",
			expirationDate: now / 1000 + 3600,
		};
		expect(
			isDashboardSessionCookie(
				{ ...cookie, name: "oidc_state" },
				"https://9r.example.com",
				now,
			),
		).toBe(false);
		expect(
			isDashboardSessionCookie(cookie, "https://other.example.com", now),
		).toBe(false);
		expect(
			isDashboardSessionCookie(
				{ ...cookie, expirationDate: now / 1000 - 1 },
				"https://9r.example.com",
				now,
			),
		).toBe(false);
		expect(
			isDashboardSessionCookie(
				{ ...cookie, value: "" },
				"https://9r.example.com",
				now,
			),
		).toBe(false);
	});
});
