import { msg } from "@lingui/core/macro";
import { i18n } from "@organon/i18n";
import { alert } from "@organon/ui/atoms/Alert";
import { getBaseName } from "renderer/lib/pathBasename";
import { getDocument } from "../../state/fileDocumentStore";
import { fileViewDecision } from "./fileViewDecision";

export function confirmFileViewChange(
	workspaceId: string,
	filePath: string,
	isCurrent = () => true,
): boolean | Promise<boolean> {
	const document = getDocument(workspaceId, filePath);
	if (!document?.dirty) return true;
	const name = getBaseName(filePath);
	return new Promise<boolean>((resolve) =>
		alert({
			onDismiss: () => resolve(false),
			title: i18n._(
				msg({
					message: `Do you want to save the changes you made to ${name}?`,
				}),
			),
			description: i18n._(
				msg({ message: "Your changes will be lost if you don't save them." }),
			),
			actions: [
				{
					label: i18n._(msg({ message: "Save" })),
					onClick: async () => {
						resolve(
							isCurrent() &&
								(await fileViewDecision(
									getDocument(workspaceId, filePath),
									"save",
								)),
						);
					},
				},
				{
					label: i18n._(msg({ message: "Don't Save" })),
					variant: "secondary",
					onClick: async () => {
						resolve(
							isCurrent() &&
								(await fileViewDecision(
									getDocument(workspaceId, filePath),
									"discard",
								)),
						);
					},
				},
				{
					label: i18n._(msg({ message: "Cancel" })),
					variant: "ghost",
					onClick: () => resolve(false),
				},
			],
		}),
	);
}
