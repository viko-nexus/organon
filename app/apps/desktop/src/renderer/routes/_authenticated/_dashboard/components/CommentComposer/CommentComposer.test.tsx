import { afterEach, beforeEach, expect, mock, test } from "bun:test";
import { act, cleanup, fireEvent, render } from "@testing-library/react";

const bindingCalls: unknown[][] = [];
mock.module("renderer/hooks/host-service/useTerminalAgentBindings", () => ({
	useTerminalAgentBindings: (...args: unknown[]) => {
		bindingCalls.push(args);
		return new Map();
	},
}));
mock.module("renderer/hooks/host-service/useWorkspaceHostUrl", () => ({
	useWorkspaceHostUrl: () => "http://host",
}));
mock.module("renderer/hooks/useV2AgentConfigs", () => ({
	useV2AgentConfigs: () => ({
		data: [{ id: "claude-1", presetId: "claude", label: "Claude" }],
	}),
}));
// The picker draws the hosts' sessions; the composer only needs its pick.
const target = await import(
	"renderer/routes/_authenticated/_dashboard/components/AgentSessionPicker/hooks/useAgentSessionTarget"
);
mock.module(
	"renderer/routes/_authenticated/_dashboard/components/AgentSessionPicker",
	() => ({ ...target, AgentSessionPicker: () => null }),
);
const { AgentCommentComposer } = await import(
	"renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/AgentCommentComposer"
);
const { PullRequestCommentComposer } = await import(
	"renderer/routes/_authenticated/_dashboard/pull-requests/components/PullRequestCodeTab/components/PullRequestCommentComposer"
);

beforeEach(() => {
	bindingCalls.length = 0;
	window.localStorage.clear();
});
afterEach(cleanup);

const callers = [
	{
		name: "the diff pane",
		root: "diff-comment",
		shortcut: true,
		render: (onSubmit: (input: unknown) => void, onCancel: () => void) =>
			render(
				<AgentCommentComposer
					workspaceId="w1"
					contextLabel="Line 3"
					placeholder="Ask the AI about these lines…"
					onCancel={onCancel}
					onSubmit={onSubmit}
				/>,
			),
	},
	{
		name: "the pull request",
		root: "pr-diff-comment",
		shortcut: false,
		render: (onSubmit: (input: unknown) => void, onCancel: () => void) =>
			render(
				<PullRequestCommentComposer
					contextLabel="Line 3"
					hostUrl="http://host"
					linkedWorkspaceId={null}
					onCancel={onCancel}
					onSubmit={onSubmit}
				/>,
			),
	},
];

for (const caller of callers) {
	test(`${caller.name}: ⌘↩ sends the trimmed comment, Enter is a new line, Esc dismisses`, async () => {
		const onSubmit = mock((_input: unknown) => {});
		const onCancel = mock(() => {});
		const view = caller.render(onSubmit, onCancel);
		const form = view.container.querySelector("form");
		expect(form?.classList.contains(caller.root)).toBe(true);
		expect(view.getByText("Line 3")).toBeTruthy();
		const box = view.container.querySelector("textarea") as HTMLTextAreaElement;
		expect(document.activeElement).toBe(box);
		// The shortcut chip next to Comment.
		expect(
			Boolean(view.container.querySelector("button[type=submit] svg")),
		).toBe(caller.shortcut);

		fireEvent.change(box, { target: { value: "  fix it  " } });
		fireEvent.keyDown(box, { key: "Enter" });
		expect(onSubmit).not.toHaveBeenCalled();
		await act(async () => {
			fireEvent.keyDown(box, { key: "Enter", metaKey: true });
		});
		expect(onSubmit).toHaveBeenCalledTimes(1);
		expect(onSubmit.mock.calls[0]?.[0]).toMatchObject({
			comment: "fix it",
			target: { kind: "new", configId: "claude-1" },
		});

		fireEvent.keyDown(box, { key: "Escape" });
		expect(onCancel).toHaveBeenCalledTimes(1);
	});

	test(`${caller.name}: an empty comment does not send`, async () => {
		const onSubmit = mock((_input: unknown) => {});
		const view = caller.render(onSubmit, () => {});
		const box = view.container.querySelector("textarea") as HTMLTextAreaElement;
		fireEvent.change(box, { target: { value: "   " } });
		await act(async () => {
			fireEvent.keyDown(box, { key: "Enter", ctrlKey: true });
		});
		expect(onSubmit).not.toHaveBeenCalled();
		const send = view.container.querySelector(
			"button[type=submit]",
		) as HTMLButtonElement;
		expect(send.disabled).toBe(true);
	});
}

test("the pull request reads no sessions without a linked workspace", () => {
	callers[1]?.render(
		() => {},
		() => {},
	);
	expect(bindingCalls[0]).toEqual(["", { enabled: false }]);
});
