import { describe, expect, it } from "bun:test";
import {
	attachmentDisplayName,
	formatAttachmentTag,
	parseAttachmentTags,
} from "./attachmentTags";

function legacyPastedMessage(
	prompt: string,
	pastes: readonly string[],
): string {
	const blocks = pastes.map(
		(paste) =>
			`<pasted_text lines="${paste.split("\n").length}">\n${paste}\n</pasted_text>`,
	);
	return [prompt, ...blocks].filter(Boolean).join("\n\n");
}

describe("attachmentTags", () => {
	it("round-trips tags appended to a message and strips them from the text", () => {
		const message = [
			"look at these",
			formatAttachmentTag({
				path: ".organon/attachments/shot.png",
				type: "image/png",
			}),
			formatAttachmentTag({
				path: ".organon/attachments/notes.txt",
				type: 'text/plain" onerror="x',
			}),
		].join("\n");

		expect(parseAttachmentTags(message)).toEqual({
			text: "look at these",
			attachments: [
				{ path: ".organon/attachments/shot.png", type: "image/png" },
				{ path: ".organon/attachments/notes.txt", type: "" },
			],
			pastedTexts: [],
		});
	});

	it("reads tags in the .organon attachments folder and the pre-rename .organon one", () => {
		const message = [
			'<attachment path=".organon/attachments/new.png" type="image/png" />',
			'<attachment path=".organon/attachments/old.png" type="image/png" />',
		].join("\n");

		expect(parseAttachmentTags(message).attachments.map((a) => a.path)).toEqual(
			[".organon/attachments/new.png", ".organon/attachments/old.png"],
		);
	});

	it("leaves tags that point outside the workspace attachments folder as plain text", () => {
		const message = [
			'<attachment path=".organon/attachments/../../../etc/passwd" type="image/png" />',
			'<attachment path="/etc/hosts" type="image/png" />',
			'<attachment path=".organon/attachments/.." type="image/png" />',
		].join("\n");

		expect(parseAttachmentTags(message)).toEqual({
			text: message,
			attachments: [],
			pastedTexts: [],
		});
	});

	it("takes trailing pasted text off first, so a tag inside a paste stays in it", () => {
		const tag = formatAttachmentTag({
			path: ".organon/attachments/shot.png",
			type: "image/png",
		});
		const paste = `log line\n${tag}`;
		const message = legacyPastedMessage(`look\n${tag}`, [paste]);

		expect(parseAttachmentTags(message)).toEqual({
			text: "look",
			attachments: [
				{ path: ".organon/attachments/shot.png", type: "image/png" },
			],
			pastedTexts: [paste],
		});
	});

	it("keeps the attached name, escaped, and falls back to the file on disk without one", () => {
		const message = [
			formatAttachmentTag({
				path: ".organon/attachments/Organon-arm64__21_.dmg",
				type: "application/x-apple-diskimage",
				name: 'Organon-arm64 (21) "final" <v2>.dmg',
			}),
			formatAttachmentTag({
				path: ".organon/attachments/notes.txt",
				type: "text/plain",
				name: "notes.txt",
			}),
		].join("\n");

		expect(message).toContain(
			'name="Organon-arm64 (21) &quot;final&quot; &lt;v2&gt;.dmg"',
		);
		expect(message).not.toContain('name="notes.txt"');
		const { attachments } = parseAttachmentTags(message);
		expect(attachments.map(attachmentDisplayName)).toEqual([
			'Organon-arm64 (21) "final" <v2>.dmg',
			"notes.txt",
		]);
	});
});
