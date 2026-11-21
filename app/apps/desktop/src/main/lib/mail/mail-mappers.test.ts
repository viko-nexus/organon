import { describe, expect, test } from "bun:test";
import { toMailMessage, toMailSummary } from "./mail-mappers";

describe("mail mappers", () => {
	test("turns an IMAP fetch into a list row", () => {
		expect(
			toMailSummary("a1", "INBOX", {
				uid: 42,
				flags: new Set(["\\Seen"]),
				internalDate: new Date("2026-11-21T08:00:00Z"),
				envelope: {
					subject: "Invoice",
					date: new Date("2026-11-21T07:59:00Z"),
					from: [{ name: "Ana", address: "ana@x.com" }],
				},
			}),
		).toEqual({
			accountId: "a1",
			folder: "INBOX",
			uid: 42,
			from: { name: "Ana", address: "ana@x.com" },
			subject: "Invoice",
			date: "2026-11-21T07:59:00.000Z",
			seen: true,
			flagged: false,
		});
	});

	test("turns a parsed email into a message, keeping only plain fields", () => {
		const message = toMailMessage(
			{ accountId: "a1", folder: "INBOX", uid: 7, seen: false, flagged: true },
			{
				subject: "Hi",
				date: new Date("2026-11-20T00:00:00Z"),
				from: { value: [{ name: "Ana", address: "ana@x.com" }] },
				to: { value: [{ name: "", address: "me@x.com" }] },
				cc: undefined,
				replyTo: undefined,
				messageId: "<1@x.com>",
				references: "<0@x.com>",
				html: "<p>Hi</p>",
				text: "Hi",
				attachments: [
					{
						filename: "a.pdf",
						contentType: "application/pdf",
						size: 10,
						related: false,
					},
					{
						filename: "logo.png",
						contentType: "image/png",
						size: 5,
						related: true,
					},
				],
			},
		);
		expect(message).toMatchObject({
			uid: 7,
			subject: "Hi",
			from: { name: "Ana", address: "ana@x.com" },
			to: [{ name: "", address: "me@x.com" }],
			cc: [],
			references: ["<0@x.com>"],
			html: "<p>Hi</p>",
			attachments: [
				{
					index: 0,
					filename: "a.pdf",
					contentType: "application/pdf",
					size: 10,
				},
			],
		});
	});
});
