import { msg } from "@lingui/core/macro";
import { i18n } from "@organon/i18n";
import type { OpenDialogOptions } from "electron";

/** The open dialog for any picture: a profile picture, an agent icon, a logo. */
export function imagePickerOptions(): OpenDialogOptions {
	return {
		properties: ["openFile"],
		title: i18n._(msg({ message: "Select an image" })),
		filters: [
			{
				name: i18n._(msg({ message: "Images" })),
				extensions: ["png", "jpg", "jpeg", "webp"],
			},
		],
	};
}
