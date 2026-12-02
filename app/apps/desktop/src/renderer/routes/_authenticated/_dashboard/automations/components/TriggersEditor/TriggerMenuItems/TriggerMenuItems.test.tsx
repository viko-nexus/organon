import { afterEach, describe, expect, mock, test } from "bun:test";

(
	globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
).IS_REACT_ACT_ENVIRONMENT = true;

const { act, cleanup, render, within } = await import("@testing-library/react");
const { DropdownMenu, DropdownMenuContent } = await import(
	"@organon/ui/dropdown-menu"
);
const { TriggerMenuItems } = await import("./TriggerMenuItems");
const { TRIGGER_PROVIDERS } = await import("../../providers");

afterEach(cleanup);
/**
 * The Add Trigger menu, for a plan that cannot add a provider: the row is
 * badged with the tier and disabled, rather than hidden.
 */
async function menu(
	lockedLabel?: (provider: { kind: string }) => string | null,
) {
	const onPick = mock(() => {});
	let view!: ReturnType<typeof render>;
	await act(async () => {
		view = render(
			<DropdownMenu open>
				<DropdownMenuContent>
					<TriggerMenuItems
						providers={TRIGGER_PROVIDERS}
						onPick={onPick}
						lockedLabel={lockedLabel as never}
					/>
				</DropdownMenuContent>
			</DropdownMenu>,
		);
	});
	return { ui: within(view.baseElement as HTMLElement), onPick };
}

describe("a provider the plan cannot add", () => {
	const lockSchedule = (provider: { kind: string }) =>
		provider.kind === "schedule" ? "Pro" : null;

	test("is badged with the tier it needs", async () => {
		const { ui } = await menu(lockSchedule);
		expect(ui.getByText("Pro")).toBeDefined();
	});

	// Badged, not hidden: a provider that vanished would read as unsupported
	// rather than as something a plan unlocks.
	test("is still listed and cannot be chosen", async () => {
		const { ui } = await menu(lockSchedule);
		const item = ui.getByText("Scheduled").closest("[role=menuitem]");
		expect(item?.getAttribute("data-disabled")).not.toBeNull();
	});
});

describe("a menu with nothing locked", () => {
	test("badges nothing", async () => {
		const { ui } = await menu(() => null);
		expect(ui.queryByText("Pro")).toBeNull();
	});
});
