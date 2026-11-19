import { afterEach, describe, expect, mock, test } from "bun:test";
import type { SidebarSlideMode } from "renderer/routes/_authenticated/_dashboard/components/SidebarSlide";
import type { PaneArea } from "./WorkspaceSplitLayout";

(
	globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
).IS_REACT_ACT_ENVIRONMENT = true;

const { act, cleanup, fireEvent, render } = await import(
	"@testing-library/react"
);
const { WorkspaceSplitLayout } = await import("./WorkspaceSplitLayout");

afterEach(cleanup);

const settle = () =>
	act(() => new Promise<void>((resolve) => setTimeout(resolve, 40)));

function renderLayout(
	initial: SidebarSlideMode,
	initialEdge: "left" | "right" = "right",
) {
	const activeAreaRef: { current: PaneArea } = { current: "center" };
	const onActiveAreaChange = mock((_area: PaneArea) => {});
	const onLayoutFrame = mock(() => {});
	const ui = (next: SidebarSlideMode, sideEdge = initialEdge) => (
		<WorkspaceSplitLayout
			mode={next}
			sideEdge={sideEdge}
			onLayoutFrame={onLayoutFrame}
			activeAreaRef={activeAreaRef}
			onActiveAreaChange={onActiveAreaChange}
			width={300}
			minWidth={200}
			maxWidth={Number.POSITIVE_INFINITY}
			defaultWidth={() => 300}
			onWidthChange={() => {}}
			onResizingChange={() => {}}
			keepMounted
			durationMs={1}
			side={
				<div data-pane-area="right">
					<button type="button" data-testid="side">
						side
					</button>
				</div>
			}
		>
			<div data-pane-area="center">
				<button type="button" data-testid="center">
					center
				</button>
			</div>
		</WorkspaceSplitLayout>
	);
	const result = render(ui(initial));
	return {
		...result,
		activeAreaRef,
		onActiveAreaChange,
		onLayoutFrame,
		center: () =>
			result.getByTestId("center").parentElement?.parentElement as HTMLElement,
		root: () => result.container.firstElementChild as HTMLElement,
		sidePanel: () =>
			result.getByTestId("side").closest("[data-pane-area]")
				?.parentElement as HTMLElement,
		setMode: (next: SidebarSlideMode) => result.rerender(ui(next)),
		setEdge: (edge: "left" | "right") => result.rerender(ui(initial, edge)),
	};
}

describe("WorkspaceSplitLayout", () => {
	test("the center has no hard minimum, so it can yield all its width", () => {
		const center = renderLayout("open").center();
		expect(center.className).toContain("min-w-0");
		expect(center.className).toContain("flex-1");
		expect(center.style.minWidth).toBe("");
	});

	test("the center stays mounted and is inert only while expanded", async () => {
		for (const from of ["closed", "open"] as const) {
			const layout = renderLayout(from);
			const node = layout.getByTestId("center");
			layout.setMode("expanded");
			expect(layout.center().hasAttribute("inert")).toBe(true);
			await settle();
			layout.setMode(from);
			expect(layout.center().hasAttribute("inert")).toBe(false);
			await settle();
			expect(layout.getByTestId("center")).toBe(node);
			layout.unmount();
		}
	});

	test("the area that last got a pointer or focus is the active one", () => {
		const layout = renderLayout("open");
		fireEvent.pointerDown(layout.getByTestId("side"));
		expect(layout.activeAreaRef.current).toBe("right");
		act(() => layout.getByTestId("center").focus());
		expect(layout.activeAreaRef.current).toBe("center");
		fireEvent.pointerDown(layout.center());
		expect(layout.activeAreaRef.current).toBe("center");
	});

	test("a window blur keeps the area that holds focus", () => {
		const layout = renderLayout("open");
		act(() => layout.getByTestId("side").focus());
		layout.activeAreaRef.current = "center";
		window.dispatchEvent(new Event("blur"));
		expect<PaneArea>(layout.activeAreaRef.current).toBe("right");
	});

	test("entering expanded makes the right area active", () => {
		const layout = renderLayout("open");
		layout.setMode("expanded");
		expect(layout.activeAreaRef.current).toBe("right");
	});

	test("reports the active area only when it changes", () => {
		const layout = renderLayout("open");
		fireEvent.pointerDown(layout.getByTestId("side"));
		fireEvent.pointerDown(layout.getByTestId("side"));
		act(() => layout.getByTestId("center").focus());
		expect(layout.onActiveAreaChange.mock.calls).toEqual([
			["right"],
			["center"],
		]);
	});

	test("the side sits on the right by default, resized from its left edge", () => {
		const layout = renderLayout("open");
		expect(layout.root().className).not.toContain("flex-row-reverse");
		expect(layout.sidePanel().className).toContain("border-l");
	});

	test("a left side is drawn first and resized from its right edge", () => {
		const layout = renderLayout("open", "left");
		expect(layout.root().className).toContain("flex-row-reverse");
		expect(layout.sidePanel().className).toContain("border-r");
		expect(layout.sidePanel().className).not.toContain("border-l");
	});

	test("switching sides keeps both areas mounted and lays panes out again", () => {
		const layout = renderLayout("open");
		const center = layout.getByTestId("center");
		const side = layout.getByTestId("side");
		layout.onLayoutFrame.mockClear();
		layout.setEdge("left");
		expect(layout.getByTestId("center")).toBe(center);
		expect(layout.getByTestId("side")).toBe(side);
		expect(layout.onLayoutFrame).toHaveBeenCalled();
	});
});
