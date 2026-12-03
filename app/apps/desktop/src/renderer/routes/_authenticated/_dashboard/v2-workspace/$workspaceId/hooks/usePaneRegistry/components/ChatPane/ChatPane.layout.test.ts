import { expect, test } from "bun:test";

// DOM test environments do not lay out flex children; actual widths are checked over CDP.
test("the chat wrapper fills and can shrink inside a narrow horizontal pane", async () => {
	const source = await Bun.file(
		new URL("./ChatPane.tsx", import.meta.url),
	).text();
	const wrapper = source.match(/<div className="([^"]+)">\s*<EarlierChats/);
	expect(wrapper).not.toBeNull();
	const classes = wrapper?.[1]?.split(/\s+/) ?? [];
	expect(classes).toContain("w-full");
	expect(classes).toContain("min-w-0");
});
