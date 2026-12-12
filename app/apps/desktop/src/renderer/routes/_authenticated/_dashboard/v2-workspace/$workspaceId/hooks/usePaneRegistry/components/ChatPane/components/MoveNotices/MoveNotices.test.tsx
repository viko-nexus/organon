import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { MoveNotices } from "./MoveNotices";

test("names each of the newest three moves, OpenBot's way, with its time", () => {
	const at = new Date(2026, 11, 12, 14, 26).getTime();
	const html = renderToStaticMarkup(
		<MoveNotices
			moves={[
				{ to: "Old", from: "x", at },
				{ to: "Codex", from: "Claude", reason: "usage_limit", at },
				{ to: "9Router", from: "Codex", at },
				{ to: "Claude", from: "9Router" },
			]}
		/>,
	);
	expect(html).not.toContain("Old");
	expect(html).toContain("Usage limit reached. Switched to Codex.");
	expect(html).toContain("Switched to 9Router.");
	expect(html).toContain("Switched to Claude.");
	expect(html.match(/<time /g)).toHaveLength(2);
	expect(renderToStaticMarkup(<MoveNotices moves={[]} />)).toBe("");
});
