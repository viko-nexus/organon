import { afterEach, describe, expect, it } from "bun:test";
import { closeTargetArea } from "./closeTargetArea";

afterEach(() => {
	document.body.innerHTML = "";
});

function area(name: "center" | "right") {
	const element = document.createElement("div");
	element.setAttribute("data-pane-area", name);
	const input = element.appendChild(document.createElement("textarea"));
	document.body.appendChild(element);
	return input;
}

describe("closeTargetArea", () => {
	const base = {
		cover: "none" as const,
		sideEdge: "right" as const,
		rightOpen: true,
		activeArea: "right" as const,
		focused: null,
	};

	it("acts on the last focused area when no layer is open", () => {
		expect(closeTargetArea(base)).toBe("right");
		expect(closeTargetArea({ ...base, activeArea: "center" })).toBe("center");
		expect(closeTargetArea({ ...base, rightOpen: false })).toBe("center");
	});

	it("under a drawer, acts only on the visible chat pane while focus is in it", () => {
		const drawer = { ...base, cover: "partial" as const };
		expect(closeTargetArea({ ...drawer, focused: area("right") })).toBe(
			"right",
		);
		// Focus in the drawer or the covered center: the chat pane was only
		// the last focused area.
		const inDrawer = document.body.appendChild(
			document.createElement("section"),
		);
		expect(closeTargetArea({ ...drawer, focused: inDrawer })).toBeNull();
		expect(closeTargetArea({ ...drawer, focused: area("center") })).toBeNull();
		expect(closeTargetArea({ ...drawer, focused: null })).toBeNull();
		const right = area("right");
		expect(
			closeTargetArea({ ...drawer, focused: right, rightOpen: false }),
		).toBeNull();
		// Left of the center, the panel is under the drawer too.
		expect(
			closeTargetArea({ ...drawer, focused: right, sideEdge: "left" }),
		).toBeNull();
	});

	it("under a drawer, body focus acts on the chat pane only after a click in it", () => {
		const drawer = { ...base, cover: "partial" as const };
		// A click on a chat tab or empty pane space since the layer opened.
		expect(closeTargetArea({ ...drawer, focused: document.body })).toBe(
			"right",
		);
		// A "right" from before the layer opened was reset to center.
		expect(
			closeTargetArea({
				...drawer,
				activeArea: "center",
				focused: document.body,
			}),
		).toBeNull();
		// Focus in the drawer, even with a fresh click in the chat pane.
		const inDrawer = document.body.appendChild(document.createElement("input"));
		expect(closeTargetArea({ ...drawer, focused: inDrawer })).toBeNull();
		expect(
			closeTargetArea({ ...base, cover: "full", focused: document.body }),
		).toBeNull();
	});

	it("in full page, acts on nothing: the chat pane is covered too", () => {
		expect(
			closeTargetArea({ ...base, cover: "full", focused: area("right") }),
		).toBeNull();
	});
});
