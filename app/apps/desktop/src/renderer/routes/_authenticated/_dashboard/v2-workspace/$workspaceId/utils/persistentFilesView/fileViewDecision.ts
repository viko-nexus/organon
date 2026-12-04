type Document = {
	save: () => Promise<{ status: string }>;
	reload: () => Promise<void>;
};

export async function fileViewDecision(
	document: Document | null,
	choice: "save" | "discard" | "cancel",
): Promise<boolean> {
	if (choice === "cancel") return false;
	if (!document) return true;
	try {
		if (choice === "save") return (await document.save()).status === "saved";
		await document.reload();
		return true;
	} catch {
		return false;
	}
}
