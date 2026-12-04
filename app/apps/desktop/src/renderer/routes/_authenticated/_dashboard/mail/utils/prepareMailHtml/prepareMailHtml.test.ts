import { describe, expect, test } from "bun:test";
import { prepareMailHtml, textToMailHtml } from "./prepareMailHtml";

const parse = (srcdoc: string) =>
	new DOMParser().parseFromString(srcdoc, "text/html");

describe("prepareMailHtml", () => {
	test("keeps sanitized sender body styles and selectors together with their text colors", () => {
		const { srcdoc } = prepareMailHtml(
			`<html><head><style>.invitation p { color: #e5e7eb; }</style></head><body class="invitation" style="background-color: #171717; color: #e5e7eb" onload="unsafe()"><p>Fixture invitation</p></body></html>`,
			{ allowRemoteImages: false },
		);
		const doc = parse(srcdoc);
		expect(doc.body.className).toBe("invitation");
		expect(doc.body.style.backgroundColor).toBe("#171717");
		expect(doc.body.style.color).toBe("#e5e7eb");
		expect(doc.body.getAttribute("onload")).toBeNull();
	});

	test("keeps a legacy sender body background paired with light text", () => {
		const { srcdoc } = prepareMailHtml(
			`<body bgcolor="#171717"><p style="color:#e5e7eb">Fixture invitation</p></body>`,
			{ allowRemoteImages: false },
		);
		const doc = parse(srcdoc);
		expect(doc.body.getAttribute("bgcolor")).toBe("#171717");
	});

	test("does not promote legacy colors above the sender stylesheet", () => {
		const { srcdoc } = prepareMailHtml(
			`<html><head><style>body { background-color:#171717; color:#e5e7eb }</style></head><body bgcolor="#ffffff" text="#111111"><p style="color:#e5e7eb">Fixture invitation</p></body></html>`,
			{ allowRemoteImages: false },
		);
		const doc = parse(srcdoc);
		expect(doc.body.style.backgroundColor).toBe("");
		expect(doc.body.style.color).toBe("");
		expect(doc.body.getAttribute("bgcolor")).toBe("#ffffff");
		expect(doc.body.getAttribute("text")).toBe("#111111");
	});

	test("removes scripts, frames, forms' targets, meta refresh and base", () => {
		const { srcdoc } = prepareMailHtml(
			`<html><head><meta http-equiv="refresh" content="0;url=https://x"><base href="https://evil"><style>p{color:red}</style></head>
			<body><p onclick="steal()">Hi</p><script>steal()</script><iframe src="about:blank"></iframe><object data="x"></object></body></html>`,
			{ allowRemoteImages: false },
		);
		const doc = parse(srcdoc);
		expect(doc.querySelector("script")).toBeNull();
		expect(doc.querySelector("iframe")).toBeNull();
		expect(doc.querySelector("object")).toBeNull();
		expect(doc.querySelector('meta[http-equiv="refresh"]')).toBeNull();
		expect(doc.querySelector('base[href="https://evil"]')).toBeNull();
		expect(doc.querySelector("p")?.getAttribute("onclick")).toBeNull();
		expect(
			[...doc.querySelectorAll("style")].some((style) =>
				style.textContent?.includes("color:red"),
			),
		).toBe(true);
	});

	test("blocks remote images unless allowed, and says there are some", () => {
		const html = `<p><img src="https://track.example/p.gif"><img src="data:image/png;base64,AA=="></p>`;
		const blocked = prepareMailHtml(html, { allowRemoteImages: false });
		expect(blocked.hasRemoteImages).toBe(true);
		const csp = parse(blocked.srcdoc)
			.querySelector('meta[http-equiv="Content-Security-Policy"]')
			?.getAttribute("content");
		expect(csp).toContain("default-src 'none'");
		expect(csp).toContain("img-src data:");
		expect(csp).not.toContain("https:");
		const allowed = prepareMailHtml(html, { allowRemoteImages: true });
		expect(
			parse(allowed.srcdoc)
				.querySelector('meta[http-equiv="Content-Security-Policy"]')
				?.getAttribute("content"),
		).toContain("img-src data: https: http:");
	});

	test("finds remote images in CSS backgrounds too", () => {
		expect(
			prepareMailHtml(`<div style="background:url(https://x/bg.png)">x</div>`, {
				allowRemoteImages: false,
			}).hasRemoteImages,
		).toBe(true);
		expect(
			prepareMailHtml("<p>plain</p>", { allowRemoteImages: false })
				.hasRemoteImages,
		).toBe(false);
	});
});

describe("textToMailHtml", () => {
	test("escapes the text and links web addresses", () => {
		const html = textToMailHtml("a <b> & see https://x.com/a?b=1");
		expect(html).toContain("a &lt;b&gt; &amp; see");
		expect(html).toContain(
			'<a href="https://x.com/a?b=1">https://x.com/a?b=1</a>',
		);
	});
});
