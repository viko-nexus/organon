import { afterEach, describe, expect, mock, test } from "bun:test";
import type { LearnedSkill } from "@organon/chat/protocol";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render } from "@testing-library/react";
import { TEST_CHAT_HOST } from "../../../../../../test-utils/TestChatHostProvider";
import { type ChatHost, ChatHostProvider } from "../../../../../ChatHost";
import { ChatPaneActionsProvider } from "../../../../../ChatPaneActionsProvider";
import { SkillNotice } from "./SkillNotice";

afterEach(cleanup);

const SUGGESTED: LearnedSkill = {
	state: "suggested",
	action: "create",
	slug: "run-focused-tests",
	lesson: "Run one test file, not the suite.",
};

function renderNotice(useSkillSave: ChatHost["useSkillSave"]) {
	return render(
		<QueryClientProvider client={new QueryClient()}>
			<ChatHostProvider host={{ ...TEST_CHAT_HOST, useSkillSave }}>
				<ChatPaneActionsProvider
					workspaceId="ws-1"
					turnChanges={{
						sessionId: "session-1",
						load: async () => null,
						undo: async () => "unsupported",
					}}
				>
					<SkillNotice itemId="item-1" skill={SUGGESTED} />
				</ChatPaneActionsProvider>
			</ChatHostProvider>
		</QueryClientProvider>,
	);
}

describe("SkillNotice", () => {
	test("saves through the host and shows the saved skill", async () => {
		const save = mock(async () => ({ ...SUGGESTED, state: "saved" as const }));
		const workspaces: (string | null)[] = [];
		const view = renderNotice((workspaceId) => {
			workspaces.push(workspaceId);
			return save;
		});

		// React Query notifies on its next tick; one tick inside act renders it, no polling.
		await act(async () => {
			fireEvent.click(view.getByRole("button"));
			await new Promise((resolve) => setTimeout(resolve, 0));
		});

		expect(save).toHaveBeenCalledWith("session-1", "item-1");
		expect(workspaces).toContain("ws-1");
		expect(view.container.textContent).toContain(
			"New skill saved: run-focused-tests",
		);
		expect(view.queryByRole("button")).toBeNull();
	});

	test("offers no Save button while the host is unknown", () => {
		const view = renderNotice(() => null);
		expect(view.queryByRole("button")).toBeNull();
	});
});
