import { describe, expect, test } from "bun:test";
import { linkWindowOpen } from "./link-window-open";

const PAGE =
	"https://app.notion.com/p/BUG-Celery-3c1c6dc1a8eb8118bd32ed68ef3e09ae";

// What Notion's "Google" button passes to window.open, measured on 2026-11-25.
const NOTION_GOOGLE_POPUP =
	"https://app.notion.com/verifyNoPopupBlockerHtmlAndRedirect?redirectUri=https%3A%2F%2Fapp.notion.com%2Fgooglepopupredirect%3FcallbackType%3Dpopup";

const GOOGLE_SIGN_IN =
	"https://accounts.google.com/o/oauth2/v2/auth?client_id=abc&redirect_uri=https%3A%2F%2Fwww.notion.so%2Fgoogle&response_type=code&scope=openid";

describe("linkWindowOpen", () => {
	test("a sign-in popup stays a real popup, so it keeps window.opener", () => {
		for (const disposition of ["new-window", "foreground-tab"] as const) {
			expect(
				linkWindowOpen({ disposition, url: GOOGLE_SIGN_IN }, PAGE),
			).toEqual({
				kind: "popup",
			});
		}
		expect(
			linkWindowOpen(
				{ disposition: "foreground-tab", url: "about:blank" },
				PAGE,
			),
		).toEqual({ kind: "popup" });
	});

	test("a sized popup to the page's own site stays a popup, like Notion's Google sign-in", () => {
		expect(
			linkWindowOpen(
				{ disposition: "new-window", url: NOTION_GOOGLE_POPUP },
				PAGE,
			),
		).toEqual({ kind: "popup" });
		expect(
			linkWindowOpen(
				{ disposition: "new-window", url: "https://www.notion.so/login" },
				"https://app.notion.so/p/abc",
			),
		).toEqual({ kind: "popup" });
	});

	test("a popup to another site, or a plain new tab to the same site, loads in the page", () => {
		expect(
			linkWindowOpen(
				{ disposition: "new-window", url: "https://evil.example/login" },
				PAGE,
			),
		).toEqual({ kind: "load", url: "https://evil.example/login" });
		expect(
			linkWindowOpen(
				{ disposition: "foreground-tab", url: NOTION_GOOGLE_POPUP },
				PAGE,
			),
		).toEqual({ kind: "load", url: NOTION_GOOGLE_POPUP });
		expect(
			linkWindowOpen(
				{ disposition: "new-window", url: "https://notion.so.evil.example/x" },
				"https://www.notion.so/p/abc",
			),
		).toEqual({ kind: "load", url: "https://notion.so.evil.example/x" });
	});

	test("a new window to another site, sized or not, loads in the same page", () => {
		for (const disposition of ["new-window", "foreground-tab"] as const) {
			expect(
				linkWindowOpen(
					{ disposition, url: "https://www.notion.so/help" },
					"https://mail.google.com/mail/u/0/",
				),
			).toEqual({ kind: "load", url: "https://www.notion.so/help" });
		}
	});

	test("anything that is not a web page is refused", () => {
		expect(
			linkWindowOpen(
				{
					disposition: "foreground-tab",
					url: "javascript:alert(1)",
				},
				PAGE,
			),
		).toEqual({ kind: "deny" });
		expect(
			linkWindowOpen(
				{ disposition: "new-window", url: "file:///etc/hosts" },
				"file:///etc/passwd",
			),
		).toEqual({ kind: "deny" });
	});
});
