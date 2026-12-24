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
	test("under a drawer, the chat pane's close fires and a covered pane's does not", () => {
		const closed = mock((_area: string) => {});
		// As useWorkspaceHotkeys: kept on for the visible chat pane, acting on
		// the area closeTargetArea picks from where focus is.
		function Close() {
			useHotkey(
				"CLOSE_PANE",
				() => {
					const area = closeTargetArea({
						cover: "partial",
						sideEdge: "right",
						rightOpen: true,
						activeArea: "right",
						focused: document.activeElement,
					});
					if (area) closed(area);
				},
				{ enabledWhileSuspended: true },
			);
			return null;
		}
		const focusIn = (paneArea: string) => {
			const element = document.createElement("div");
			element.setAttribute("data-pane-area", paneArea);
			const input = element.appendChild(document.createElement("input"));
			document.body.appendChild(element);
			input.focus();
		};
		render(
			<HotkeysSuspendedContext.Provider value>
				<Close />
			</HotkeysSuspendedContext.Provider>,
		);
		focusIn("right");
		pressClosePane();
		expect(closed).toHaveBeenCalledTimes(1);
		expect(closed).toHaveBeenLastCalledWith("right");

		focusIn("center");
		pressClosePane();
		expect(closed).toHaveBeenCalledTimes(1);
	});
});
