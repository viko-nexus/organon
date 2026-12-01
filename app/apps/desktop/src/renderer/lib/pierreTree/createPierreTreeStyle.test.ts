import { expect, test } from "bun:test";
import { createPierreTreeStyle } from "./createPierreTreeStyle";

test("the Files tab reads like VS Code's explorer: 13px names and its git colours", () => {
	const style = createPierreTreeStyle({
		levelIndent: 8,
		fontSize: "13px",
	}) as Record<string, string>;
	expect(style["--trees-font-size-override"]).toBe("13px");
	expect(style["--trees-status-modified-override"]).toBe(
		"var(--git-decoration-modified)",
	);
	expect(style["--trees-status-untracked-override"]).toBe(
		"var(--git-decoration-untracked)",
	);
	expect(
		(createPierreTreeStyle({ levelIndent: 8 }) as Record<string, string>)[
			"--trees-font-size-override"
		],
	).toBe("var(--text-xs)");
});
