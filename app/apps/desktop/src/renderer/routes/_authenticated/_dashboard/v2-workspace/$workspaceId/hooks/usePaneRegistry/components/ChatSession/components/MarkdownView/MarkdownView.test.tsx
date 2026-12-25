import { afterEach, expect, test } from "bun:test";

(
	globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
).IS_REACT_ACT_ENVIRONMENT = true;

const {
	createMemoryHistory,
	createRootRoute,
	createRouter,
	RouterContextProvider,
} = await import("@tanstack/react-router");
const { cleanup, render } = await import("@testing-library/react");
const { ChatPaneActionsProvider } = await import(
	"@organon/chat-ui/ChatPaneActionsProvider"
);
const { collectHighlights } = await import(
	"@organon/chat-ui/Transcript/utils/transcriptHighlights"
);
const { MarkdownView } = await import("./MarkdownView");

afterEach(cleanup);

test("find matches settled and streaming Markdown blocks", () => {
	const router = createRouter({
		routeTree: createRootRoute(),
		history: createMemoryHistory(),
	});
	const message = (text: string) => (
		<RouterContextProvider router={router}>
			<ChatPaneActionsProvider>
				<MarkdownView findItemId="message-1" text={text} />
			</ChatPaneActionsProvider>
		</RouterContextProvider>
	);
	const text = "A first report.\n\nA second report.";
	const view = render(message(text));
	const current = { rowKey: "row-1", itemId: "message-1", occurrence: 1 };
	const plan = collectHighlights(view.container, "report", current);
	expect(plan.ranges).toHaveLength(2);
	expect(plan.current?.startContainer.textContent).toBe("A second report.");

	view.rerender(message(`${text}\n\n\`\`\`text\nstreamed report`));
	const streaming = collectHighlights(view.container, "report", {
		...current,
		occurrence: 2,
	});
	expect(streaming.ranges).toHaveLength(3);
	expect(streaming.current?.toString()).toBe("report");
	expect(streaming.current?.startContainer.textContent).toContain(
		"streamed report",
	);
});
