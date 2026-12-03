import { describe, expect, test } from "bun:test";
import { createRightPane, getRightPaneOptions } from "./paneOptions";

describe("createRightPane", () => {
	test("builds an openable pane for every option", () => {
		const deps = {
			mintTerminalId: () => "terminal-1",
			browserUrl: "https://example.com",
		};
		const panes = getRightPaneOptions().map((option) =>
			createRightPane(option.kind, deps),
		);

		expect(panes.map((pane) => pane.kind)).toEqual([
			"terminal",
			"browser",
			"browser",
			"diff",
			"files",
			"pages-list",
		]);
		expect(panes.find((pane) => pane.kind === "browser")?.data).toEqual({
			url: "https://example.com",
		});
		expect(createRightPane("incognito-browser", deps)).toEqual({
			kind: "browser",
			data: { url: "https://example.com", incognito: true },
		});
		expect(panes.find((pane) => pane.kind === "terminal")?.data).toEqual({
			terminalId: "terminal-1",
			createOnAttach: true,
		});
	});
});
