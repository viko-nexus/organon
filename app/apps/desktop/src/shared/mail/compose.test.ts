import { describe, expect, test } from "bun:test";
import {
	buildQuotedBodies,
	forwardSubject,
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

describe("buildQuotedBodies", () => {
	const original = {
		text: "Hello\n\n\n\n\nSee https://x.com",
		html: '<p>Hello</p><script>steal()</script><p><a href="https://x.com">See</a></p>',
	};

	test("a reply puts my text first and quotes the original, in text and HTML", () => {
		const bodies = buildQuotedBodies({
			text: "Thanks <3",
			mode: "reply",
			header: "On 21 Nov, Ana wrote:",
			original,
		});
		expect(bodies.text).toBe(
			"Thanks <3\n\nOn 21 Nov, Ana wrote:\n> Hello\n>\n> See https://x.com",
		);
		expect(bodies.html).toContain("Thanks &lt;3");
		expect(bodies.html).toContain("<blockquote");
		expect(bodies.html).toContain('<a href="https://x.com">See</a>');
		expect(bodies.html).not.toContain("<script");
	});

	test("a forward keeps the original under the forward header", () => {
		const bodies = buildQuotedBodies({
			text: "FYI",
			mode: "forward",
			header: "---------- Forwarded message ---------\nFrom: Ana",
			original: { text: "Hello", html: null },
		});
		expect(bodies.text).toBe(
			"FYI\n\n---------- Forwarded message ---------\nFrom: Ana\n\nHello",
		);
		expect(bodies.html).toContain("From: Ana");
		expect(bodies.html).not.toContain("<blockquote");
		expect(bodies.html).toContain("Hello");
	});

	test("uses my formatted HTML when the editor gives one", () => {
		const bodies = buildQuotedBodies({
			text: "Hi there",
			html: "<p><strong>Hi</strong> there</p>",
			mode: "reply",
			header: "On 21 Nov, Ana wrote:",
			original: { text: "Hello", html: null },
		});
		expect(bodies.html.startsWith("<p><strong>Hi</strong> there</p>")).toBe(
			true,
		);
		expect(bodies.text.startsWith("Hi there")).toBe(true);
	});
});
