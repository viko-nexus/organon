import { afterAll, describe, expect, test } from "bun:test";
import { GlobalRegistrator } from "@happy-dom/global-registrator";
import { TEST_CHAT_HOST } from "../../test-utils/TestChatHostProvider";
import type { ChatHost } from "../ChatHost";

const alreadyRegistered = GlobalRegistrator.isRegistered;
if (!alreadyRegistered) GlobalRegistrator.register();
afterAll(async () => {
	if (!alreadyRegistered) await GlobalRegistrator.unregister();
});

const { render, renderHook } = await import("@testing-library/react");
const { ChatHostProvider, useChatHost } = await import("../ChatHost");
const { ChatComposer } = await import("./ChatComposer");

const used: string[] = [];
const host: ChatHost = {
	...TEST_CHAT_HOST,
	localFiles: { pathOf: () => undefined, reveal: () => {} },
	usePluginMentionProvider: () => {
		used.push("plugins");
		return {
			id: "plugins",
			trigger: "@",
			label: "Plugins",
			source: { kind: "static", load: () => [] },
		} as unknown as ReturnType<ChatHost["usePluginMentionProvider"]>;
	},
	useDictation: () => {
		used.push("dictation");
		return undefined;
	},
	useAttachmentPreview: () => {
		used.push("preview");
		return {
			onAttachmentClick: () => {},
			overlay: <div data-testid="host-overlay" />,
		};
	},
};

describe("ChatComposer", () => {
	test("takes its services from the ChatHost", () => {
		const view = render(
			<ChatHostProvider host={host}>
				<ChatComposer />
			</ChatHostProvider>,
		);
		expect(view.getByTestId("host-overlay")).toBeTruthy();
		expect(used).toEqual(["plugins", "dictation", "preview"]);
		view.unmount();
	});

	test("outside a ChatHostProvider it says so", () => {
		expect(() => renderHook(() => useChatHost())).toThrow(
			"A chat component was rendered outside ChatHostProvider.",
		);
	});
});
