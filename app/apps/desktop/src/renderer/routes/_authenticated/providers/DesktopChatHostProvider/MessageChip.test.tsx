import { afterEach, expect, mock, test } from "bun:test";
import {
	ChatPaneActionsProvider,
	type OpenLink,
} from "@organon/chat-ui/ChatPaneActionsProvider";
import { MessageChip } from "@organon/chat-ui/Transcript/components/UserMessageRow/components/UserMessageText/components/MessageChip";
import { linkChip } from "@organon/chat-ui/utils/linkChip";
import type { AppRouter } from "@organon/host-service/trpc";
import { workspaceTrpc } from "@organon/workspace-client";
import { QueryClient } from "@tanstack/react-query";
import {
	act,
	cleanup,
	fireEvent,
	render,
	screen,
	waitFor,
} from "@testing-library/react";
import type { TRPCLink } from "@trpc/client";
import { TRPCClientError } from "@trpc/client";
import { observable } from "@trpc/server/observable";
import { DesktopChatHostProvider } from ".";
import { DESKTOP_CHAT_HOST } from "./DesktopChatHostProvider";

afterEach(cleanup);

const URL_PR = "https://github.com/organon-sh/organon/pull/8329";
const ITEM = {
	kind: "pr",
	repo: "organon-sh/organon",
	number: 8329,
	url: URL_PR,
	title: "feat(chat): load whole sessions",
	state: "merged",
	draft: false,
	stateReason: null,
	summary: "Loads a session through an outline plus item bodies.",
	author: { login: "AviPeltz", avatarUrl: null },
	baseRefName: "main",
	headRefName: "feat/chat-whole-sessions",
	labels: [{ name: "desktop", color: "1d76db" }],
	assignees: [{ login: "AviPeltz", avatarUrl: null }],
	updatedAt: new Date(Date.now() - 3 * 60 * 60 * 1000).toISOString(),
};

const URL_ISSUE = "https://github.com/acme/widgets/issues/42";

function renderChip(
	answer: () => unknown,
	url: string = URL_PR,
	openLink: OpenLink = () => true,
) {
	const chip = linkChip(
		url,
		{ webUrl: "http://127.0.0.1:4890", isDark: false },
		DESKTOP_CHAT_HOST,
	);
	if (!chip) throw new Error("not a link");
	const asked: unknown[] = [];
	const trpcLink: TRPCLink<AppRouter> = () => (call) =>
		observable((observer) => {
			asked.push(call.op.input);
			try {
				observer.next({ result: { data: answer() } });
				observer.complete();
			} catch (error) {
				observer.error(TRPCClientError.from(error as Error));
			}
		});
	const view = render(
		<workspaceTrpc.Provider
			client={workspaceTrpc.createClient({ links: [trpcLink] })}
			queryClient={new QueryClient()}
		>
			<ChatPaneActionsProvider openLink={openLink} workspaceId="workspace-1">
				<MessageChip chip={chip} link={url} />
			</ChatPaneActionsProvider>
		</workspaceTrpc.Provider>,
		{ wrapper: DesktopChatHostProvider },
	);
	return { asked, view, chip: view.getByRole("link") };
}

test("a pull request chip looks as the composer drew it and asks for details only when the pointer or focus arrives", async () => {
	const { asked, chip } = renderChip(() => ITEM);
	await act(async () => {});
	expect(chip.textContent).toBe("organon-sh/organon#8329");
	expect(chip.getAttribute("href")).toBe(URL_PR);
	expect(chip.querySelector(".prompt-input-chip img")).not.toBeNull();
	expect(asked).toEqual([]);

	chip.focus();
	await screen.findByText("feat(chat): load whole sessions");
	expect(asked).toEqual([
		{ owner: "organon-sh", repo: "organon", kind: "pr", number: 8329 },
	]);
	const card = screen
		.getByText("organon-sh/organon")
		.closest("div[class*=p-3]") as HTMLElement;
	expect(card.textContent).toContain("Merged");
	expect(card.textContent).toContain("main ← feat/chat-whole-sessions");
	expect(card.textContent).toContain("desktop");
	expect(card.textContent).toContain("AviPeltz");
	expect(card.textContent).toContain("Updated");
});

test("a lookup that fails still leaves the link usable", async () => {
	const openLink = mock<OpenLink>(() => true);
	const { chip } = renderChip(
		() => {
			throw new Error("Not Found");
		},
		URL_ISSUE,
		openLink,
	);
	expect(chip.textContent).toBe("acme/widgets#42");

	chip.focus();
	expect(
		await screen.findByText(
			"Details are not available here, but the link still opens.",
		),
	).toBeTruthy();

	fireEvent.click(chip);
	expect(openLink.mock.calls.map(([href]) => href)).toEqual([URL_ISSUE]);
});

test("right-clicking closes the card, and copying the link leaves it closed", async () => {
	const original = Object.getOwnPropertyDescriptor(navigator, "clipboard");
	Object.defineProperty(navigator, "clipboard", {
		configurable: true,
		value: { writeText: async () => {} },
	});
	try {
		const { chip } = renderChip(() => ITEM);
		chip.focus();
		await screen.findByText("feat(chat): load whole sessions");

		fireEvent.contextMenu(chip);
		const copy = await screen.findByText("Copy Link");
		expect(screen.queryByText("feat(chat): load whole sessions")).toBeNull();

		fireEvent.click(copy);
		await waitFor(() => expect(screen.queryByText("Copy Link")).toBeNull());
		expect(document.activeElement).not.toBe(chip);
		expect(screen.queryByText("feat(chat): load whole sessions")).toBeNull();
	} finally {
		if (original) Object.defineProperty(navigator, "clipboard", original);
		else Reflect.deleteProperty(navigator, "clipboard");
	}
});

test("the card links to the pasted URL, and opening it closes the card", async () => {
	const files = `${URL_PR}/files`;
	const openLink = mock<OpenLink>(() => true);
	renderChip(() => ITEM, files, openLink);
	screen.getByRole("link").focus();
	const title = await screen.findByText("feat(chat): load whole sessions");
	expect(title.closest("a")?.getAttribute("href")).toBe(files);

	fireEvent.click(screen.getByText("Open on GitHub"));
	expect(openLink.mock.calls.map(([href]) => href)).toEqual([files]);
	await waitFor(() =>
		expect(screen.queryByText("feat(chat): load whole sessions")).toBeNull(),
	);
});
