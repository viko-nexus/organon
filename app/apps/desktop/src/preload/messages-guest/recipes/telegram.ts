/*
 * Adapted from the Telegram recipe 3.4.5 (recipes/telegram/webview.js),
 * https://github.com/ferdium/ferdium-recipes, MIT,
 * Copyright (c) 2022 Ferdium Contributors.
 * Changes for Organon: TypeScript, sign-in is reported, and the dialog title,
 * link-click capture, old-web CSS and window.electron hack are left out.
 */
import type { Recipe } from "../recipe-runtime";

export const telegramRecipe: Recipe = (api) => {
	const isWebK = () =>
		document
			.querySelector('meta[property="og:url"]')
			?.getAttribute("content")
			?.includes("/k/") ?? false;

	const webZCount = () => {
		let direct = 0;
		let group = 0;
		for (const badge of document.querySelectorAll(
			".chat-list .ListItem.private .ChatBadge.unread:not(.muted)",
		)) {
			direct += api.safeParseInt(badge.textContent);
		}
		for (const badge of document.querySelectorAll(
			".chat-list .ListItem.group .ChatBadge.unread:not(.muted)",
		)) {
			group += api.safeParseInt(badge.textContent);
		}
		api.setBadge(direct, group);
		api.setSignedIn(document.querySelector(".chat-list") !== null);
	};

	const webKCount = () => {
		let direct = 0;
		let group = 0;
		for (const element of document.querySelectorAll<HTMLElement>(
			".rp:not(.is-muted)",
		)) {
			const badge = element.querySelector(".dialog-subtitle-badge");
			if (!badge) continue;
			const value = api.safeParseInt(badge.textContent);
			if (Number(element.dataset.peerId) > 0) direct += value;
			else group += value;
		}
		api.setBadge(direct, group);
		api.setSignedIn(document.querySelector(".chatlist") !== null);
	};

	api.loop(() => {
		if (isWebK()) webKCount();
		else webZCount();
	});
};
