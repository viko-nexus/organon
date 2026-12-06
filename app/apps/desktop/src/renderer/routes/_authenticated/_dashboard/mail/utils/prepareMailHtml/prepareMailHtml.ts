const REMOVED =
	"script, iframe, frame, frameset, object, embed, applet, base, meta, link, noscript, portal";
const REMOTE_URL = /url\(\s*['"]?\s*(https?:)?\/\//i;

const STYLE = `
html { color-scheme: light !important; }
body { margin: 16px; font: 14px/1.5 -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; overflow-wrap: anywhere; }
:where(body:not([text])) { color: #1f1f1f; }
:where(body:not([bgcolor])) { background: #ffffff; }
img { max-width: 100%; height: auto; }
pre.mail-text { white-space: pre-wrap; font: inherit; margin: 0; }
blockquote { margin: 0 0 0 8px; padding-left: 8px; border-left: 2px solid #ccc; }
`;

function escapeHtml(value: string): string {
	return value
		.replace(/&/g, "&amp;")
		.replace(/</g, "&lt;")
		.replace(/>/g, "&gt;")
		.replace(/"/g, "&quot;");
}

/** Plain-text mail as HTML, with web addresses as links. */
export function textToMailHtml(text: string): string {
	const linked = escapeHtml(text).replace(
		/https?:\/\/[^\s<>"]+/g,
		(url) => `<a href="${url}">${url}</a>`,
	);
	return `<pre class="mail-text">${linked}</pre>`;
}

/**
 * Builds the document shown in the mail frame. The frame runs no scripts, and
 * its Content-Security-Policy loads nothing from the internet unless remote
 * images are allowed, so tracking pixels and remote CSS stay off.
 */
export function prepareMailHtml(
	html: string,
	options: { allowRemoteImages: boolean },
): { srcdoc: string; hasRemoteImages: boolean } {
	const doc = new DOMParser().parseFromString(html, "text/html");
	for (const element of doc.querySelectorAll(REMOVED)) element.remove();
	let hasRemoteImages = false;
	for (const element of doc.querySelectorAll("*")) {
		for (const attribute of [...element.attributes]) {
			const name = attribute.name.toLowerCase();
			if (name.startsWith("on") || name === "formaction" || name === "action") {
				element.removeAttribute(attribute.name);
				continue;
			}
			const value = attribute.value;
			if (
				((name === "src" || name === "srcset" || name === "background") &&
					/^\s*(https?:)?\/\//i.test(value)) ||
				(name === "style" && REMOTE_URL.test(value))
			) {
				hasRemoteImages = true;
			}
			if (/^\s*javascript:/i.test(value))
				element.removeAttribute(attribute.name);
		}
	}
	for (const style of doc.querySelectorAll("style")) {
		if (REMOTE_URL.test(style.textContent ?? "")) hasRemoteImages = true;
	}
	const imageSources = options.allowRemoteImages
		? "data: https: http:"
		: "data:";
	const csp = `default-src 'none'; style-src 'unsafe-inline'; img-src ${imageSources}; font-src data:; media-src data:`;
	const styles = [...doc.querySelectorAll("style")]
		.map((style) => style.outerHTML)
		.join("");
	for (const style of doc.querySelectorAll("style")) style.remove();
	const body = doc.body;
	const srcdoc = `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${csp}"><style>${STYLE}</style>${styles}</head>${body.outerHTML}</html>`;
	return { srcdoc, hasRemoteImages };
}
