import { afterEach, describe, expect, mock, test } from "bun:test";

(
	globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
).IS_REACT_ACT_ENVIRONMENT = true;

const { act, cleanup, fireEvent, render, within } = await import(
	"@testing-library/react"
);
const { DropdownMenu, DropdownMenuContent } = await import(
	"@organon/ui/dropdown-menu"
);
const { ModelPanel } = await import("./ModelPanel");
type Switcher = import("../../types").AgentSwitcher;

afterEach(cleanup);

const PROVIDERS: Pick<Switcher, "currentPresetId" | "agents"> = {
	currentPresetId: "claude",
	agents: [
		{ presetId: "claude", label: "Claude", models: [] },
		{
			presetId: "claude",
			configId: "cfg-9",
			label: "9Router",
			models: [{ id: "opus", label: "Opus" }],
		},
		{
			presetId: "codex",
			label: "Codex",
			models: [{ id: "gpt", label: "GPT" }],
		},
	],
};

async function panel(
	switcher: Pick<Switcher, "currentPresetId" | "agents"> &
		Partial<Switcher> = PROVIDERS,
) {
	const onSwitch = mock(() => {});
	const onPick = mock(() => {});
	let view!: ReturnType<typeof render>;
	await act(async () => {
		view = render(
			<DropdownMenu open>
				<DropdownMenuContent>
					<ModelPanel
						agentSwitcher={{ ...switcher, onSwitch }}
						model={undefined}
						onPick={onPick}
						searchRef={{ current: null }}
					/>
				</DropdownMenuContent>
			</DropdownMenu>,
		);
	});
	return { ui: within(view.baseElement as HTMLElement), onSwitch, onPick };
}

describe("ModelPanel provider tabs", () => {
	test("a click on another provider's tab moves the chat there on its default model", async () => {
		const { ui, onSwitch } = await panel();
		fireEvent.click(ui.getByRole("tab", { name: "9Router" }));
		expect(onSwitch).toHaveBeenCalledWith(
			"claude",
			null,
			"cfg-9",
			"claude:cfg-9",
		);
		fireEvent.click(ui.getByRole("tab", { name: "Codex" }));
		expect(onSwitch).toHaveBeenLastCalledWith(
			"codex",
			null,
			undefined,
			"codex",
		);
	});

	test("tabs are the provider list's entries: a login or a 9Router upstream moves the chat by its key", async () => {
		const { ui, onSwitch } = await panel({
			currentPresetId: "claude",
			currentKey: "claude:/team",
			agents: [
				{ key: "claude:", presetId: "claude", label: "Claude · a", models: [] },
				{
					key: "claude:/team",
					presetId: "claude",
					label: "Claude · b",
					models: [],
				},
				{
					key: "9router:codex",
					presetId: "claude",
					configId: "cfg-9",
					label: "9Router · OpenAI Codex",
					tabLabel: "9Router",
					models: [{ id: "codex", label: "codex" }],
				},
			],
		});
		expect(ui.getByRole("tab", { name: "Claude · b · In use" })).toBeDefined();
		fireEvent.click(ui.getByRole("tab", { name: "Claude · a" }));
		expect(onSwitch).toHaveBeenLastCalledWith(
			"claude",
			null,
			undefined,
			"claude:",
		);
		fireEvent.click(ui.getByRole("tab", { name: "9Router · OpenAI Codex" }));
		expect(onSwitch).toHaveBeenLastCalledWith(
			"claude",
			null,
			"cfg-9",
			"9router:codex",
		);
	});

	test("duplicate provider tab names display their distinct upstream labels", async () => {
		const { ui } = await panel({
			currentPresetId: "claude",
			currentKey: "9router:codex",
			agents: [
				{
					key: "9router:codex",
					presetId: "claude",
					configId: "cfg-9",
					label: "9Router · OpenAI Codex",
					tabLabel: "9Router",
					models: [],
				},
				{
					key: "9router:claude",
					presetId: "claude",
					configId: "cfg-9",
					label: "9Router · Claude Code",
					tabLabel: "9Router",
					models: [],
				},
			],
		});
		expect(
			ui.getByRole("tab", { name: "9Router · OpenAI Codex · In use" })
				.textContent,
		).toContain("OpenAI Codex");
		expect(
			ui.getByRole("tab", { name: "9Router · Claude Code" }).textContent,
		).toContain("Claude Code");
	});

	test("a click on the current or favorites tab and Tab cycling only view", async () => {
		const { ui, onSwitch } = await panel();
		fireEvent.click(ui.getByRole("tab", { name: "Favorites" }));
		fireEvent.click(ui.getByRole("tab", { name: "Claude · In use" }));
		const search = ui.getByLabelText("Search models");
		fireEvent.keyDown(search, { key: "Tab" });
		expect(
			ui.getByRole("tab", { name: "9Router" }).getAttribute("aria-selected"),
		).toBe("true");
		fireEvent.keyDown(search, { key: "Tab" });
		expect(ui.getByText("GPT")).toBeDefined();
		expect(onSwitch).not.toHaveBeenCalled();
	});

	test("a favorite of the chat's agent stays on the login in use", async () => {
		window.localStorage.setItem(
			"chatFavoriteModels",
			JSON.stringify([{ presetId: "claude", id: "opus", label: "Opus" }]),
		);
		const { ui, onSwitch, onPick } = await panel({
			currentPresetId: "claude",
			currentKey: "claude:/team",
			agents: [
				{ key: "claude:", presetId: "claude", label: "Claude · a", models: [] },
				{
					key: "claude:/team",
					presetId: "claude",
					label: "Claude · b",
					models: [],
				},
			],
		});
		fireEvent.click(ui.getByRole("tab", { name: "Favorites" }));
		fireEvent.click(ui.getByText("Opus"));
		expect(onPick).toHaveBeenCalledWith("opus");
		expect(onSwitch).not.toHaveBeenCalled();
		window.localStorage.removeItem("chatFavoriteModels");
	});
});
