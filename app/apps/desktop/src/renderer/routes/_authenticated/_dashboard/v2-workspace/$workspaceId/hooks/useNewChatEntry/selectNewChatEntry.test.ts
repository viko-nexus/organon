import { expect, test } from "bun:test";
import { selectNewChatEntry } from "./selectNewChatEntry";

test("failed account selection aborts new chat rather than returning a mislabeled entry", async () => {
	const entry = {
		key: "claude:/b",
		label: "Claude B",
		iconId: "claude",
		exhausted: false,
		launch: { presetId: "claude", account: "claude:/b" },
	};
	await expect(
		selectNewChatEntry(
			entry,
			[{ agent: "claude", selection: "/b", isDefault: false }],
			async () => {
				throw new Error("account failed");
			},
		),
	).rejects.toThrow("account failed");
});
