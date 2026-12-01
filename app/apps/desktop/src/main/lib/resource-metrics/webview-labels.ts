import path from "node:path";

const AREA_BY_PARTITION: Record<string, string> = {
	"organon-links": "link",
	browser: "browser",
};

/**
 * "messages · web.whatsapp.com": which feature a web page belongs to (from its
 * session's storage folder) and which site it shows. A session kept only in
 * memory (incognito browsing) has no folder.
 */
export function webviewLabel(storagePath: string | null, url: string): string {
	const partition = storagePath ? path.basename(storagePath) : "browser";
	const area = partition.startsWith("messages-")
		? "messages"
		: (AREA_BY_PARTITION[partition] ?? partition);
	// Only the host goes to the log: never a path, query, local file or data URL.
	let site = "page";
	try {
		const parsed = new URL(url);
		site = parsed.host || parsed.protocol.replace(/:$/, "");
	} catch {}
	return `${area} · ${site}`;
}
