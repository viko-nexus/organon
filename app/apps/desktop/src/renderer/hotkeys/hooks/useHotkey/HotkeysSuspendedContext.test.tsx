import { afterEach, describe, expect, mock, test } from "bun:test";

(
	globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
).IS_REACT_ACT_ENVIRONMENT = true;

const { act, cleanup, render } = await import("@testing-library/react");
const { getDispatchChord, HotkeysSuspendedContext, useHotkey } = await import(
	"renderer/hotkeys"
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
});
