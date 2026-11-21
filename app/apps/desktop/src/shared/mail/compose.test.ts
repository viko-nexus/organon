import { describe, expect, test } from "bun:test";
import {
	forwardSubject,
	quoteBody,
	replyAllRecipients,
	replySubject,
} from "./compose";

describe("compose helpers", () => {
	test("prefixes subjects once", () => {
		expect(replySubject("Meeting")).toBe("Re: Meeting");
		expect(replySubject("RE: Meeting")).toBe("RE: Meeting");
		expect(forwardSubject("Meeting")).toBe("Fwd: Meeting");
		expect(forwardSubject("Fwd: Meeting")).toBe("Fwd: Meeting");
	});

	test("quotes the original text under a header line", () => {
		expect(quoteBody("Hi\nsee you", "On 21 Nov, Ana wrote:")).toBe(
			"\n\nOn 21 Nov, Ana wrote:\n> Hi\n> see you",
		);
	});

	test("reply-all keeps everyone but me, once each", () => {
		expect(
			replyAllRecipients({
				me: "Me@Example.com",
				from: ["ana@x.com"],
				to: ["me@example.com", "budi@x.com"],
				cc: ["ana@x.com", "cici@x.com"],
			}),
		).toEqual({ to: ["ana@x.com", "budi@x.com"], cc: ["cici@x.com"] });
	});
});
