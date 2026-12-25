import { afterEach, expect, mock, test } from "bun:test";
import { act, cleanup, render } from "@testing-library/react";
import type { AgentProfile } from "renderer/routes/_authenticated/hooks/useAgentProfiles";
import { useChatModuleStore } from "renderer/stores/chat-module";

let configs: { id: string; presetId: string; label: string; env: object }[] =
	[];
mock.module("renderer/hooks/useV2AgentConfigs", () => ({
	useV2AgentConfigs: () => ({ data: configs }),
}));
// Their own queries; not part of the Brain group.
mock.module("./components/AgentSkills", () => ({ AgentSkills: () => null }));
mock.module("./components/BackupModels", () => ({ BackupModels: () => null }));
const { AgentPanel } = await import("./AgentPanel");

const agent = {
	id: "a1",
	name: "Dev",
	title: "",
	description: "",
	instructions: "",
	rules: null,
	provider: "claude-1",
	model: "opus",
	reasoningEffort: null,
	providerAccountId: null,
	backupModels: null,
} as unknown as AgentProfile;

const panel = (profile = agent) =>
	render(
		<AgentPanel
			agent={profile}
			hostUrl="http://host"
			reset={0}
			onSave={() => {}}
			onSaveLong={async () => {}}
		/>,
	);

afterEach(() => {
	cleanup();
	act(() => useChatModuleStore.getState().setPart("pickers", false));
	configs = [];
});

test("with pickers off, the Brain group keeps its three dropdowns", () => {
	act(() => useChatModuleStore.getState().setPart("pickers", false));
	configs = [{ id: "claude-1", presetId: "claude", label: "Claude", env: {} }];
	const view = panel();
	for (const id of ["agent-provider", "agent-model", "agent-effort"]) {
		expect(view.container.querySelector(`#${id}`)).not.toBeNull();
	}
	expect(view.container.querySelector("[data-footer-label]")).toBeNull();
});

test("with pickers on, one shared picker shows the provider's model", () => {
	act(() => useChatModuleStore.getState().setPart("pickers", true));
	configs = [{ id: "claude-1", presetId: "claude", label: "Claude", env: {} }];
	const view = panel();
	expect(view.container.querySelector("#agent-provider")).toBeNull();
	const pill = view.container.querySelector("button[data-footer-label]");
	expect(pill?.textContent).toContain("Opus");
});

test("with pickers on and no chat provider, it shows the default", () => {
	act(() => useChatModuleStore.getState().setPart("pickers", true));
	const view = panel({ ...agent, provider: null, model: null });
	expect(view.container.querySelector("button[data-footer-label]")).toBeNull();
	expect(view.getByText("Brain").parentElement?.textContent).toContain(
		"Default",
	);
});
