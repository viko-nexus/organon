/*
 * Adapted from the Hangouts Chat recipe 1.8.4 (recipes/hangoutschat/webview.js),
 * https://github.com/ferdium/ferdium-recipes, MIT,
 * Copyright (c) 2022 Ferdium Contributors.
 * Changes for Organon: TypeScript, counts go through safeParseInt, sign-in and
 * the account photo are reported, and the target=_blank click capture is left
 * out (the app opens those links in the default browser).
 */
import type { Recipe } from "../recipe-runtime";

const DIRECT_SELECTOR = 'div[data-section-type="1"] div.TeR7uc';
const SPACES_SELECTOR = 'div[data-section-type="2"] div.TeR7uc';

export function googleChatLoginRedirect(href: string): string | null {
	const url = new URL(href);
	if (
		url.hostname === "workspace.google.com" &&
		href.includes("products/chat/")
	) {
		return "https://accounts.google.com/AccountChooser?continue=https://chat.google.com/?referrer=2";
	}
	return null;
}

/**
 * The signed-in account's photo on the Google bar's account button. The size
 * in the address is raised so the 64 px copy stays sharp.
 */
export function findGoogleChatAvatar(): string | null {
	const image = document.querySelector<HTMLImageElement>(
		'img.gbii[src^="https://"]',
	);
	if (!image?.src) return null;
	return image.src.replace(/=s\d+(?=-|$)/, "=s96");
}

export const googleChatRecipe: Recipe = (api) => {
	const redirect = googleChatLoginRedirect(location.href);
	if (redirect) {
		location.href = redirect;
		return;
	}
	api.loop(() => {
		if (location.hostname === "accounts.google.com") {
			api.setSignedIn(false);
			return;
		}
		api.setBadge(
			document.querySelector(DIRECT_SELECTOR)?.textContent,
			document.querySelector(SPACES_SELECTOR)?.textContent,
		);
		if (document.querySelector("div[data-section-type]")) api.setSignedIn(true);
		api.setAvatar(findGoogleChatAvatar());
	});
};
