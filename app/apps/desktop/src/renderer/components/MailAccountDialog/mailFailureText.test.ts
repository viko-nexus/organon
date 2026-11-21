import { describe, expect, test } from "bun:test";
import { mailFailureText } from "./mailFailureText";

const labels = { refused: "Refused.", unreachable: "Unreachable." };

describe("mailFailureText", () => {
	test("puts the server's reason under a plain sentence", () => {
		expect(
			mailFailureText(
				{
					kind: "auth",
					message: "[ALERT] Application-specific password required",
				},
				labels,
			),
		).toBe("Refused.\n[ALERT] Application-specific password required");
		expect(
			mailFailureText({ kind: "connect", message: "ETIMEDOUT" }, labels),
		).toBe("Unreachable.\nETIMEDOUT");
		expect(
			mailFailureText(
				{ kind: "missing", message: "Not an email address" },
				labels,
			),
		).toBe("Not an email address");
	});
});
