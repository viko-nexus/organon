import { afterAll, afterEach, describe, expect, mock, test } from "bun:test";
import { GlobalRegistrator } from "@happy-dom/global-registrator";

const alreadyRegistered = GlobalRegistrator.isRegistered;
if (!alreadyRegistered) GlobalRegistrator.register();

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
afterAll(async () => {
	if (!alreadyRegistered) await GlobalRegistrator.unregister();
});
const agents = [
	{ key: "claude:", presetId: "claude", label: "Claude · a", models: [] },
	{ key: "claude:/team", presetId: "claude", label: "Claude · b", models: [] },
	{
		key: "9router:codex",
		presetId: "claude",
		configId: "cfg-9",
		label: "9Router · OpenAI Codex",
		models: [{ id: "codex", label: "codex" }],
	},
	{
		key: "9router:claude",
		presetId: "claude",
		configId: "cfg-9",
		label: "9Router · Claude Code",
		models: [],
	},
];
async function panel(currentKey = "claude:/team", favorites?: boolean) {
	const onSwitch = mock(() => {}),
		onPick = mock(() => {});
	let view!: ReturnType<typeof render>;
	await act(async () => {
		view = render(
			<DropdownMenu open>
				<DropdownMenuContent>
					<ModelPanel
						isDark={false}
						agentSwitcher={
							{
								currentPresetId: "claude",
								currentKey,
								agents,
								onSwitch,
							} satisfies Switcher
						}
						model={undefined}
						onPick={onPick}
						searchRef={{ current: null }}
						favorites={favorites}
					/>
				</DropdownMenuContent>
			</DropdownMenu>,
		);
	});
	return { ui: within(view.baseElement as HTMLElement), onSwitch, onPick };
}
describe("ModelPanel provider dropdown", () => {
	test("one dropdown names the active provider and replaces the horizontal tabs", async () => {
		const { ui } = await panel();
		expect(
			ui.getByRole("combobox", { name: "Provider" }).textContent,
		).toContain("Claude · b");
		expect(ui.queryByRole("tablist")).toBeNull();
	});
	test("choosing an upstream switches by its entry key without changing the confirmed label", async () => {
		const { ui, onSwitch } = await panel();
		const trigger = ui.getByRole("combobox", { name: "Provider" });
		fireEvent.keyDown(trigger, { key: "ArrowDown" });
		fireEvent.click(ui.getByRole("option", { name: "9Router · OpenAI Codex" }));
		expect(onSwitch).toHaveBeenCalledTimes(1);
		expect(onSwitch).toHaveBeenCalledWith(
			"claude",
			null,
			"cfg-9",
			"9router:codex",
		);
		expect(trigger.textContent).toContain("Claude · b");
	});
	test("choosing the current provider is a no-op and preserves entry distinctions", async () => {
		const { ui, onSwitch } = await panel();
		fireEvent.keyDown(ui.getByRole("combobox", { name: "Provider" }), {
			key: "ArrowDown",
		});
		expect(ui.getAllByRole("option").map((e) => e.textContent)).toEqual([
			"Claude · a",
			"Claude · b",
			"9Router · OpenAI Codex",
			"9Router · Claude Code",
		]);
		fireEvent.click(ui.getByRole("option", { name: "Claude · b" }));
		expect(onSwitch).not.toHaveBeenCalled();
	});
	test("Tab does not expose models from a hidden provider while the dropdown names the current login", async () => {
		const { ui, onSwitch } = await panel();
		const search = ui.getByLabelText("Search models");
		fireEvent.keyDown(search, { key: "Tab" });
		expect(
			ui.getByRole("combobox", { name: "Provider" }).textContent,
		).toContain("Claude · b");
		expect(ui.queryByText("codex")).toBeNull();
		fireEvent.change(search, { target: { value: "codex" } });
		fireEvent.keyDown(search, { key: "Enter" });
		expect(onSwitch).not.toHaveBeenCalled();
	});
	test("favorites keep the chat on its current login", async () => {
		window.localStorage.setItem(
			"chatFavoriteModels",
			JSON.stringify([{ presetId: "claude", id: "opus", label: "Opus" }]),
		);
		try {
			const { ui, onSwitch, onPick } = await panel();
			fireEvent.click(ui.getByRole("button", { name: "Favorites" }));
			fireEvent.click(ui.getByText("Opus"));
			expect(onPick).toHaveBeenCalledWith("opus");
			expect(onSwitch).not.toHaveBeenCalled();
		} finally {
			window.localStorage.removeItem("chatFavoriteModels");
		}
	});
});

test("favorites off: no stars and no Favorites tab", async () => {
	const on = await panel("9router:codex");
	expect(on.ui.queryByRole("button", { name: "Favorites" })).not.toBeNull();
	expect(
		on.ui.queryAllByRole("button", { name: "Add to favorites" }).length,
	).toBe(1);
	cleanup();
	const off = await panel("9router:codex", false);
	expect(off.ui.queryByRole("button", { name: "Favorites" })).toBeNull();
	expect(off.ui.queryAllByRole("button", { name: "Add to favorites" })).toEqual(
		[],
	);
});
