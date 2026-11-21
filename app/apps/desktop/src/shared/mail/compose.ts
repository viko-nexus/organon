export function replySubject(subject: string): string {
	return /^re:/i.test(subject.trim()) ? subject : `Re: ${subject}`;
}

export function forwardSubject(subject: string): string {
	return /^(fwd?|fw):/i.test(subject.trim()) ? subject : `Fwd: ${subject}`;
}

export function replyAllRecipients(input: {
	me: string;
	from: string[];
	to: string[];
	cc: string[];
}): { to: string[]; cc: string[] } {
	const me = input.me.toLowerCase();
	const seen = new Set<string>([me]);
	const take = (addresses: string[]) =>
		addresses.filter((address) => {
			const key = address.toLowerCase();
			if (seen.has(key)) return false;
			seen.add(key);
			return true;
		});
	const to = take([...input.from, ...input.to]);
	const cc = take(input.cc);
	return { to, cc };
}

const escapeHtml = (value: string) =>
	value
		.replace(/&/g, "&amp;")
		.replace(/</g, "&lt;")
		.replace(/>/g, "&gt;")
		.replace(/"/g, "&quot;");

const textAsHtml = (value: string) =>
	escapeHtml(value).replace(/\r?\n/g, "<br>");

/** Runs of empty lines from HTML-to-text conversion become one. */
const tidyText = (value: string) =>
	value
		.replace(/\r\n/g, "\n")
		.replace(/\n{3,}/g, "\n\n")
		.trim();

const withoutScripts = (html: string) =>
	html
		.replace(/<script[\s\S]*?<\/script>/gi, "")
		.replace(/<script[^>]*>/gi, "");

const QUOTE_STYLE =
	"margin:0 0 0 0.8ex;border-left:1px solid #ccc;padding-left:1ex";

/**
 * The text and HTML of a reply or forward: my message first, then the
 * original under a header, quoted for a reply and kept as is for a forward.
 */
export function buildQuotedBodies(input: {
	text: string;
	/** My message as formatted by the editor; plain text is used without it. */
	html?: string;
	mode: "reply" | "forward";
	header: string;
	original: { text: string; html: string | null };
}): { text: string; html: string } {
	const originalText = tidyText(input.original.text);
	const originalHtml = input.original.html
		? withoutScripts(input.original.html)
		: textAsHtml(originalText);
	const header = `<div>${textAsHtml(input.header)}</div>`;
	const mine = input.html ?? `<div>${textAsHtml(input.text)}</div>`;
	if (input.mode === "reply") {
		const quoted = originalText
			.split("\n")
			.map((line) => (line ? `> ${line}` : ">"))
			.join("\n");
		return {
			text: `${input.text}\n\n${input.header}\n${quoted}`,
			html: `${mine}<br>${header}<blockquote style="${QUOTE_STYLE}">${originalHtml}</blockquote>`,
		};
	}
	return {
		text: `${input.text}\n\n${input.header}\n\n${originalText}`,
		html: `${mine}<br>${header}<br>${originalHtml}`,
	};
}
