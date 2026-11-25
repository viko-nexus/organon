import { describe, expect, test } from "bun:test";
import { isMessagesSignInPopup, linkWindowOpen } from "./link-window-open";

const GOOGLE_SIGN_IN =
	"https://accounts.google.com/o/oauth2/v2/auth?client_id=abc&redirect_uri=https%3A%2F%2Fwww.notion.so%2Fgoogle&response_type=code&scope=openid";

describe("linkWindowOpen", () => {
	test("a sign-in popup stays a real popup, so it keeps window.opener", () => {
		expect(
			linkWindowOpen({ disposition: "new-window", url: GOOGLE_SIGN_IN }),
		).toEqual({ kind: "popup" });
		expect(
			linkWindowOpen({ disposition: "foreground-tab", url: GOOGLE_SIGN_IN }),
		).toEqual({ kind: "popup" });
		expect(
			linkWindowOpen({ disposition: "foreground-tab", url: "about:blank" }),
		).toEqual({ kind: "popup" });
	});

	test("an ordinary link opened in a new window loads in the same page", () => {
		expect(
			linkWindowOpen({
				disposition: "foreground-tab",
				url: "https://www.notion.so/help",
			}),
		).toEqual({ kind: "load", url: "https://www.notion.so/help" });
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

describe("isMessagesSignInPopup", () => {
	test("a Messages page keeps sign-in popups and sized popups on its own session", () => {
		expect(
			isMessagesSignInPopup({
				disposition: "foreground-tab",
				url: GOOGLE_SIGN_IN,
			}),
		).toBe(true);
		expect(
			isMessagesSignInPopup({
				disposition: "new-window",
				url: "https://chat.google.com/call",
			}),
		).toBe(true);
	});

	test("its links and blank windows go the way they went before", () => {
		expect(
			isMessagesSignInPopup({
				disposition: "foreground-tab",
				url: "https://www.notion.so/page",
			}),
		).toBe(false);
		expect(
			isMessagesSignInPopup({
				disposition: "foreground-tab",
				url: "about:blank",
			}),
		).toBe(false);
		expect(
			isMessagesSignInPopup({
				disposition: "new-window",
				url: "file:///etc/hosts",
			}),
		).toBe(false);
	});
});
