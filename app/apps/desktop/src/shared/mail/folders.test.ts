import { describe, expect, test } from "bun:test";
import { archiveFolder, folderRole, trashFolder } from "./folders";

const gmail = [
	{ path: "INBOX", specialUse: "\\Inbox" },
	{ path: "[Gmail]/All Mail", specialUse: "\\All" },
	{ path: "[Gmail]/Sent Mail", specialUse: "\\Sent" },
	{ path: "[Gmail]/Trash", specialUse: "\\Trash" },
];
const hostinger = [
	{ path: "INBOX" },
	{ path: "INBOX.Sent", specialUse: "\\Sent" },
	{ path: "INBOX.Trash" },
	{ path: "INBOX.Archive" },
];

describe("mail folders", () => {
	test("reads the role from the special-use flag, else from the name", () => {
		expect(folderRole({ path: "INBOX" })).toBe("inbox");
		expect(
			folderRole({ path: "[Gmail]/Sent Mail", specialUse: "\\Sent" }),
		).toBe("sent");
		expect(folderRole({ path: "INBOX.Trash" })).toBe("trash");
		expect(folderRole({ path: "Deleted Items" })).toBe("trash");
		expect(folderRole({ path: "INBOX.Archive" })).toBe("archive");
		expect(folderRole({ path: "Projects" })).toBe(null);
	});

	test("archives to All Mail on Gmail and to Archive elsewhere", () => {
		expect(archiveFolder(gmail, "gmail")).toBe("[Gmail]/All Mail");
		expect(archiveFolder(hostinger, "hostinger")).toBe("INBOX.Archive");
		expect(archiveFolder([{ path: "INBOX" }], "custom")).toBeNull();
	});

	test("finds the trash folder", () => {
		expect(trashFolder(gmail)).toBe("[Gmail]/Trash");
		expect(trashFolder(hostinger)).toBe("INBOX.Trash");
	});
});
