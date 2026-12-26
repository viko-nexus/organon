import { afterEach, expect, mock, test } from "bun:test";

const { cleanup, renderHook } = await import("@testing-library/react");
const { useAutoStartChat } = await import("./useAutoStartChat");

afterEach(cleanup);

type Props = Parameters<typeof useAutoStartChat>[0];

function setup() {
	const attaching = { current: false };
	const creates = mock(async (_harness: string, _resume?: string) => {
		attaching.current = true;
		return false;
	});
	// A new function each render, as the pane's `start` is.
	const props = (over: Partial<Props> = {}): Props => ({
		sessionId: null,
		harness: "claude-acp",
		agentSessionId: undefined,
		attaching,
		failure: null,
		start: (harness, resume) => creates(harness, resume),
		...over,
	});
	const hook = renderHook(useAutoStartChat, { initialProps: props() });
	return { attaching, creates, props, hook };
}

test("sends one create per failure across re-renders", () => {
	const { attaching, creates, props, hook } = setup();
	expect(creates).toHaveBeenCalledTimes(1);
	attaching.current = false;
	for (let render = 0; render < 5; render += 1) {
		hook.rerender(props({ failure: "This agent's chats cannot start" }));
	}
	expect(creates).toHaveBeenCalledTimes(1);
});

test("a retry by the user is not doubled, and a later failure still waits", () => {
	const { attaching, creates, props, hook } = setup();
	attaching.current = false;
	hook.rerender(props({ failure: "failed" }));
	// Start new: the pane calls `start` itself, which clears the failure while attaching.
	attaching.current = true;
	hook.rerender(props());
	attaching.current = false;
	hook.rerender(props({ failure: "failed again" }));
	hook.rerender(props({ failure: "failed again" }));
	expect(creates).toHaveBeenCalledTimes(1);
});

test("starts again when the agent session to resume changes", () => {
	const { attaching, creates, props, hook } = setup();
	attaching.current = false;
	hook.rerender(props({ failure: "failed" }));
	hook.rerender(props({ failure: "failed", agentSessionId: "agent-1" }));
	expect(creates).toHaveBeenCalledTimes(2);
	expect(creates).toHaveBeenLastCalledWith("claude-acp", "agent-1");
});
