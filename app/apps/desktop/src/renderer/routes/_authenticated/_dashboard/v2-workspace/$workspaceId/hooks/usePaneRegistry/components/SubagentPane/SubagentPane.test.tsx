import {
	afterAll,
	afterEach,
	beforeAll,
	beforeEach,
	expect,
	test,
} from "bun:test";
import type { AppRouter } from "@organon/host-service";
import { workspaceTrpc } from "@organon/workspace-client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, waitFor } from "@testing-library/react";
import type { TRPCLink } from "@trpc/client";
import { observable } from "@trpc/server/observable";
import type { ContextType } from "react";
import { DesktopChatHostProvider } from "renderer/routes/_authenticated/providers/DesktopChatHostProvider";
import { HostWorkspacesContext } from "renderer/routes/_authenticated/providers/HostWorkspacesProvider";
import { LocalHostServiceContext } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { useChatModuleStore } from "renderer/stores/chat-module";
import { SubagentPane } from "./SubagentPane";

// File icons resolve against the page URL, and the test DOM starts on about:blank.
const page = (
	window as unknown as { happyDOM: { setURL: (url: string) => void } }
).happyDOM;
beforeAll(() => page.setURL("http://localhost/"));
afterAll(() => page.setURL("about:blank"));
beforeEach(() => {
	window.localStorage.clear();
	useChatModuleStore.getState().setPart("transcripts", false);
});
afterEach(cleanup);

const answer = {
	subagent: { agentType: "Explore", endedAt: 2 },
	transcript: {
		entries: [
			{ id: "u", kind: "user", text: "Find the config", timestamp: 1_000 },
			{
				id: "c",
				kind: "tool_call",
				toolName: "Read",
				text: "/repo/config.ts",
				callId: "k1",
			},
			{ id: "r", kind: "tool_result", text: "export {}", callId: "k1" },
			{ id: "a", kind: "assistant", text: "It is in config.ts." },
		],
		size: 1,
		mtimeMs: 1,
	},
};
// The host answers the one query the pane makes.
const link: TRPCLink<AppRouter> = () => () =>
	observable((observer) => {
		observer.next({ result: { data: answer } });
		observer.complete();
	});
const trpcClient = workspaceTrpc.createClient({ links: [link] });

function view() {
	const queryClient = new QueryClient();
	return render(
		<workspaceTrpc.Provider client={trpcClient} queryClient={queryClient}>
			<QueryClientProvider client={queryClient}>
				<LocalHostServiceContext.Provider
					value={
						{ machineId: "machine-1", activeHostUrl: null } as NonNullable<
							ContextType<typeof LocalHostServiceContext>
						>
					}
				>
					<HostWorkspacesContext.Provider
						value={
							{ workspaces: [], isReady: true } as unknown as NonNullable<
								ContextType<typeof HostWorkspacesContext>
							>
						}
					>
						<DesktopChatHostProvider>
							<SubagentPane
								data={{ terminalId: "t1", subagentId: "s1", agentId: "claude" }}
								onOpenParent={() => {}}
							/>
						</DesktopChatHostProvider>
					</HostWorkspacesContext.Provider>
				</LocalHostServiceContext.Provider>
			</QueryClientProvider>
		</workspaceTrpc.Provider>,
	);
}

test("off: the subagent's transcript is its own rows", async () => {
	const screen = view();
	await waitFor(() =>
		expect(screen.getByText("It is in config.ts.")).toBeTruthy(),
	);
	expect(screen.getByText("Prompt")).toBeTruthy();
	expect(screen.getByText("export {}")).toBeTruthy();
	expect(screen.container.querySelector("[data-subagent-timeline]")).toBeNull();
});

test("on: the subagent's transcript is the chat's transcript", async () => {
	useChatModuleStore.getState().setPart("transcripts", true);
	const screen = view();
	await waitFor(() =>
		expect(screen.getByText("It is in config.ts.")).toBeTruthy(),
	);
	expect(
		screen.container.querySelector("[data-subagent-timeline='s1']"),
	).toBeTruthy();
	expect(screen.getByText("Find the config")).toBeTruthy();
	expect(screen.queryByText("Prompt")).toBeNull();
	// The call and its result make one tool row; unpaired they would group as "used 2 tools".
	expect(screen.getByText("/repo/config.ts")).toBeTruthy();
});
