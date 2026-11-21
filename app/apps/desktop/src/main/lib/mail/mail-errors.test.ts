import { describe, expect, test } from "bun:test";
import { toMailError } from "./mail-service";

describe("toMailError", () => {
	test("uses the server's own words instead of imapflow's generic message", () => {
		const error = Object.assign(new Error("Command failed"), {
			authenticationFailed: true,
			response: "[ALERT] Application-specific password required (Failure)",
		});
		const mailError = toMailError(error);
		expect(mailError.kind).toBe("auth");
		expect(mailError.message).toBe(
			"[ALERT] Application-specific password required (Failure)",
		);
	});

	test("keeps the message when the server sent none, and calls it a connection problem", () => {
		const mailError = toMailError(new Error("getaddrinfo ENOTFOUND imap.nope"));
		expect(mailError.kind).toBe("connect");
		expect(mailError.message).toBe("getaddrinfo ENOTFOUND imap.nope");
	});
});
