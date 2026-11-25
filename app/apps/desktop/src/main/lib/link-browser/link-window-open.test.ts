import { describe, expect, test } from "bun:test";
import { linkWindowOpen } from "./link-window-open";

const GOOGLE_SIGN_IN =
	"https://accounts.google.com/o/oauth2/v2/auth?client_id=abc&redirect_uri=https%3A%2F%2Fwww.notion.so%2Fgoogle&response_type=code&scope=openid";

describe("linkWindowOpen", () => {
	test("a sign-in popup stays a real popup, so it keeps window.opener", () => {
		for (const disposition of ["new-window", "foreground-tab"] as const) {
			expect(linkWindowOpen({ disposition, url: GOOGLE_SIGN_IN })).toEqual({
				kind: "popup",
			});
		}
		expect(
			linkWindowOpen({ disposition: "foreground-tab", url: "about:blank" }),
		).toEqual({ kind: "popup" });
	});

	test("any other new window, sized or not, loads in the same page", () => {
		for (const disposition of ["new-window", "foreground-tab"] as const) {
			expect(
				linkWindowOpen({ disposition, url: "https://www.notion.so/help" }),
			).toEqual({ kind: "load", url: "https://www.notion.so/help" });
		}
	});

	test("anything that is not a web page is refused", () => {
		expect(
			linkWindowOpen({
				disposition: "foreground-tab",
				url: "javascript:alert(1)",
			}),
		).toEqual({ kind: "deny" });
		expect(
			linkWindowOpen({ disposition: "new-window", url: "file:///etc/hosts" }),
		).toEqual({ kind: "deny" });
	});
});
