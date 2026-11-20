import type { MessagesServiceId } from "shared/messages/catalog";
import type { Recipe } from "../recipe-runtime";
import { googleChatRecipe } from "./googlechat";
import { telegramRecipe } from "./telegram";
import { whatsappRecipe } from "./whatsapp";

const RECIPES: { id: MessagesServiceId; hosts: string[]; run: Recipe }[] = [
	{ id: "whatsapp", hosts: ["web.whatsapp.com"], run: whatsappRecipe },
	{ id: "telegram", hosts: ["web.telegram.org"], run: telegramRecipe },
	{
		id: "googlechat",
		hosts: [
			"chat.google.com",
			"mail.google.com",
			"workspace.google.com",
			"accounts.google.com",
		],
		run: googleChatRecipe,
	},
];

export function recipeForHost(
	hostname: string,
): { id: MessagesServiceId; run: Recipe } | null {
	return RECIPES.find((recipe) => recipe.hosts.includes(hostname)) ?? null;
}
