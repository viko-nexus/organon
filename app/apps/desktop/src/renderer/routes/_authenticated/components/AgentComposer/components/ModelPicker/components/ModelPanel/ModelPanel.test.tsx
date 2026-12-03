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

afterEach(cleanup);

async function panel() {
	const onSwitch = mock(() => {});
	let view!: ReturnType<typeof render>;
	await act(async () => {
		view = render(
			<DropdownMenu open>
				<DropdownMenuContent>
					<ModelPanel
						agentSwitcher={{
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
							onSwitch,
						}}
						model={undefined}
						onPick={() => {}}
						searchRef={{ current: null }}
					/>
				</DropdownMenuContent>
			</DropdownMenu>,
		);
	});
	return { ui: within(view.baseElement as HTMLElement), onSwitch };
}

describe("ModelPanel provider tabs", () => {
	test("a click on another provider's tab moves the chat there on its default model", async () => {
		const { ui, onSwitch } = await panel();
		fireEvent.click(ui.getByRole("tab", { name: "9Router" }));
		expect(onSwitch).toHaveBeenCalledWith("claude", null, "cfg-9");
		fireEvent.click(ui.getByRole("tab", { name: "Codex" }));
		expect(onSwitch).toHaveBeenLastCalledWith("codex", null, undefined);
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
});
