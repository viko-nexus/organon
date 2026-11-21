import { afterEach, describe, expect, test } from "bun:test";
import { createRecipeRuntime } from "../recipe-runtime";
import { googleChatLoginRedirect, googleChatRecipe } from "./googlechat";
import { recipeForHost } from "./index";
import { telegramRecipe } from "./telegram";
import { countWhatsAppChats, findWhatsAppAvatar } from "./whatsapp";

function runRecipe(
	recipe: (api: ReturnType<typeof createRecipeRuntime>["api"]) => void,
) {
	const sent: unknown[] = [];
	const runtime = createRecipeRuntime({
		sendToHost: (_channel, payload) => sent.push(payload),
		insertCSS: () => {},
		runInMainWorld: () => {},
		blobToDataUrl: async () => null,
	});
	recipe(runtime.api);
	runtime.poll();
	return sent.at(-1);
}

afterEach(() => {
	document.head.innerHTML = "";
	document.body.innerHTML = "";
});

describe("recipeForHost", () => {
	test("picks the recipe by host name", () => {
		expect(recipeForHost("web.whatsapp.com")?.id).toBe("whatsapp");
		expect(recipeForHost("web.telegram.org")?.id).toBe("telegram");
		expect(recipeForHost("chat.google.com")?.id).toBe("googlechat");
		expect(recipeForHost("mail.google.com")?.id).toBe("googlechat");
		expect(recipeForHost("workspace.google.com")?.id).toBe("googlechat");
		expect(recipeForHost("accounts.google.com")?.id).toBe("googlechat");
		expect(recipeForHost("example.com")).toBeNull();
	});
});

describe("WhatsApp", () => {
	test("counts unread chats, muted ones as indirect, and skips archived", () => {
		expect(
			countWhatsAppChats([
				{ unreadCount: 2, muteExpiration: 0 },
				{ unreadCount: 3, muteExpiration: 1_900_000_000 },
				{ unreadCount: 4, isAutoMuted: true },
				{ unreadCount: 5, archive: true },
				{ unreadCount: 0 },
				{ unreadCount: 1 },
			]),
		).toEqual({ direct: 3, indirect: 7 });
	});
});

describe("WhatsApp photo", () => {
	test("reports the photo on the profile button in the navigation footer", () => {
		document.body.innerHTML = `
			<div data-testid="navbar-footer-section">
				<button data-navbar-item="true" aria-label="Media"><span></span></button>
				<button data-navbar-item="true" aria-label="Anda">
					<div><img src="https://media-cgk1-2.cdn.whatsapp.net/v/p.jpg?oh=1"></div>
				</button>
			</div>`;
		expect(findWhatsAppAvatar()).toBe(
			"https://media-cgk1-2.cdn.whatsapp.net/v/p.jpg?oh=1",
		);
		document.body.innerHTML = "";
		expect(findWhatsAppAvatar()).toBeNull();
	});
});

describe("Telegram", () => {
	test("counts the web A (Z) chat list", () => {
		document.body.innerHTML = `
			<div class="chat-list">
				<div class="ListItem private"><span class="ChatBadge unread">2</span></div>
				<div class="ListItem private"><span class="ChatBadge unread muted">9</span></div>
				<div class="ListItem group"><span class="ChatBadge unread">4</span></div>
			</div>`;
		expect(runRecipe(telegramRecipe)).toEqual({
			direct: 2,
			indirect: 4,
			signedIn: true,
		});
	});

	test("counts the web K chat list", () => {
		document.head.innerHTML = `<meta property="og:url" content="https://web.telegram.org/k/">`;
		document.body.innerHTML = `
			<ul class="chatlist">
				<a class="rp" data-peer-id="15"><div class="dialog-subtitle-badge">3</div></a>
				<a class="rp" data-peer-id="-100"><div class="dialog-subtitle-badge">6</div></a>
				<a class="rp is-muted" data-peer-id="16"><div class="dialog-subtitle-badge">8</div></a>
			</ul>`;
		expect(runRecipe(telegramRecipe)).toEqual({
			direct: 3,
			indirect: 6,
			signedIn: true,
		});
	});
});

describe("Google Chat", () => {
	test("counts direct messages and spaces", () => {
		document.body.innerHTML = `
			<div data-section-type="1"><div class="TeR7uc">5</div></div>
			<div data-section-type="2"><div class="TeR7uc">2</div></div>`;
		expect(runRecipe(googleChatRecipe)).toEqual({
			direct: 5,
			indirect: 2,
			signedIn: true,
		});
	});

	test("sends the product landing page to the account chooser", () => {
		expect(
			googleChatLoginRedirect("https://workspace.google.com/products/chat/"),
		).toBe(
			"https://accounts.google.com/AccountChooser?continue=https://chat.google.com/?referrer=2",
		);
		expect(googleChatLoginRedirect("https://chat.google.com/")).toBeNull();
	});
});
