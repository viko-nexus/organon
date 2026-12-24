import { afterEach, describe, expect, mock, test } from "bun:test";

(
	globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
).IS_REACT_ACT_ENVIRONMENT = true;

const { act, cleanup, render } = await import("@testing-library/react");
const { getDispatchChord, HotkeysSuspendedContext, useHotkey } = await import(
	"renderer/hotkeys"
);
const { closeTargetArea } = await import(
	"renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/utils/closeTargetArea"
);

afterEach(cleanup);

function ClosePane({ onClose }: { onClose: () => void }) {
	useHotkey("CLOSE_PANE", onClose);
	return null;
}

function pressClosePane() {
	const parts = (getDispatchChord("CLOSE_PANE") ?? "").split("+");
	const letter = parts.at(-1) ?? "";
	const init: KeyboardEventInit = {
		key: letter,
		code: `Key${letter.toUpperCase()}`,
		metaKey: parts.includes("meta"),
		ctrlKey: parts.includes("ctrl"),
		shiftKey: parts.includes("shift"),
		altKey: parts.includes("alt"),
		bubbles: true,
		cancelable: true,
	};
	act(() => {
		document.dispatchEvent(new KeyboardEvent("keydown", init));
		document.dispatchEvent(new KeyboardEvent("keyup", init));
	});
}

function Workspace({
	suspended,
	onClose,
}: {
	suspended: boolean;
	onClose: () => void;
}) {
	return (
		<HotkeysSuspendedContext.Provider value={suspended}>
			<ClosePane onClose={onClose} />
		</HotkeysSuspendedContext.Provider>
	);
}

describe("HotkeysSuspendedContext", () => {
	test("a workspace under a layer ignores its hotkeys until the layer closes", () => {
		const onClose = mock(() => {});
		const view = render(<Workspace suspended onClose={onClose} />);
		pressClosePane();
		expect(onClose).not.toHaveBeenCalled();

		view.rerender(<Workspace suspended={false} onClose={onClose} />);
		pressClosePane();
		expect(onClose).toHaveBeenCalledTimes(1);
	});

	test("a hotkey outside the workspace keeps working", () => {
		const outside = mock(() => {});
		render(
			<>
				<Workspace suspended onClose={() => {}} />
				<ClosePane onClose={outside} />
			</>,
		);
		pressClosePane();
		expect(outside).toHaveBeenCalledTimes(1);
	});

	// CLOSE_PANE (⌘W): CLOSE_TAB's test chord holds ctrl+alt, which this
	// DOM reads as AltGraph, so useHotkey ignores it.
	test("under a layer, the chat pane's close fires and a covered pane's does not", () => {
		const closed = mock((_area: string) => {});
		// As useWorkspaceHotkeys: kept on for the visible chat pane, acting on
		// the area closeTargetArea picks.
		function Close({ activeArea }: { activeArea: "center" | "right" }) {
			useHotkey(
				"CLOSE_PANE",
				() => {
					const area = closeTargetArea({
						coveredByLayer: true,
						sideEdge: "right",
						rightOpen: true,
						activeArea,
					});
					if (area) closed(area);
				},
				{ enabledWhileSuspended: true },
			);
			return null;
		}
		const view = render(
			<HotkeysSuspendedContext.Provider value>
				<Close activeArea="right" />
			</HotkeysSuspendedContext.Provider>,
		);
		pressClosePane();
		expect(closed).toHaveBeenCalledTimes(1);
		expect(closed).toHaveBeenLastCalledWith("right");

		view.rerender(
			<HotkeysSuspendedContext.Provider value>
				<Close activeArea="center" />
			</HotkeysSuspendedContext.Provider>,
		);
		pressClosePane();
		expect(closed).toHaveBeenCalledTimes(1);
	});
});
