import { msg } from "@lingui/core/macro";
import { i18n } from "@organon/i18n";
import type { OpenDialogOptions } from "electron";

/** The open dialog for any picture: a profile picture, an agent icon, a logo. */
export function imagePickerOptions(): OpenDialogOptions {
	const prompt = i18n._(msg({ message: "Select an image" }));
	return {
		properties: ["openFile"],
		title: prompt,
		// macOS shows the message; its open panel has no title.
		message: prompt,
		filters: [
			{
				name: i18n._(msg({ message: "Images" })),
				extensions: ["png", "jpg", "jpeg", "webp"],
			},
		],
	};
}
