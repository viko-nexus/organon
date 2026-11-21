import type { MailProviderId } from "./providers";

export type MailFolderRole =
	| "inbox"
	| "sent"
	| "drafts"
	| "trash"
	| "junk"
	| "archive"
	| "all";

export interface MailFolderLike {
	path: string;
	specialUse?: string;
}

const SPECIAL_USE: Record<string, MailFolderRole> = {
	"\\Inbox": "inbox",
	"\\Sent": "sent",
	"\\Drafts": "drafts",
	"\\Trash": "trash",
	"\\Junk": "junk",
	"\\Archive": "archive",
	"\\All": "all",
};

const NAMES: [RegExp, MailFolderRole][] = [
	[/^inbox$/i, "inbox"],
	[/^(sent|sent items|sent mail|sent messages)$/i, "sent"],
	[/^drafts?$/i, "drafts"],
	[/^(trash|deleted|deleted items|deleted messages|bin)$/i, "trash"],
	[/^(junk|spam|bulk mail)$/i, "junk"],
	[/^(archive|archives)$/i, "archive"],
];

export function folderRole(folder: MailFolderLike): MailFolderRole | null {
	if (folder.specialUse && SPECIAL_USE[folder.specialUse]) {
		return SPECIAL_USE[folder.specialUse] ?? null;
	}
	if (folder.path.toUpperCase() === "INBOX") return "inbox";
	const leaf = folder.path.split(/[./]/).pop() ?? folder.path;
	for (const [pattern, role] of NAMES) {
		if (pattern.test(leaf)) return role;
	}
	return null;
}

const findRole = (folders: MailFolderLike[], role: MailFolderRole) =>
	folders.find((folder) => folderRole(folder) === role)?.path ?? null;

/** Gmail archives by leaving the inbox, which keeps the mail in All Mail. */
export function archiveFolder(
	folders: MailFolderLike[],
	provider: MailProviderId,
): string | null {
	return provider === "gmail"
		? findRole(folders, "all")
		: findRole(folders, "archive");
}

export function trashFolder(folders: MailFolderLike[]): string | null {
	return findRole(folders, "trash");
}

export function sentFolder(folders: MailFolderLike[]): string | null {
	return findRole(folders, "sent");
}
