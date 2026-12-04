import { msg } from "@lingui/core/macro";
import { i18n } from "@organon/i18n";
import { alert } from "@organon/ui/atoms/Alert";
import { getBaseName } from "renderer/lib/pathBasename";
import { getDocument } from "../../state/fileDocumentStore";

export function confirmFileViewChange(workspaceId: string, filePath: string): boolean | Promise<boolean> {
	const document = getDocument(workspaceId, filePath);
	if (!document?.dirty) return true;
	const name = getBaseName(filePath);
	return new Promise<boolean>((resolve) => alert({
		onDismiss: () => resolve(false),
		title: i18n._(msg({ message: `Do you want to save the changes you made to ${name}?` })),
		description: i18n._(msg({ message: "Your changes will be lost if you don't save them." })),
		actions: [
			{ label: i18n._(msg({ message: "Save" })), onClick: async () => {
				const current = getDocument(workspaceId, filePath);
				resolve(!current || (await current.save()).status === "saved");
			} },
			{ label: i18n._(msg({ message: "Don't Save" })), variant: "secondary", onClick: async () => {
				await getDocument(workspaceId, filePath)?.reload();
				resolve(true);
			} },
			{ label: i18n._(msg({ message: "Cancel" })), variant: "ghost", onClick: () => resolve(false) },
		],
	}));
}
