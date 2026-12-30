import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { SessionStepsLine } from "./SessionStepsLine";

test("says step for a session of one step and steps for more", () => {
	expect(
		renderToStaticMarkup(<SessionStepsLine contextTokens={6000} steps={1} />),
	).toContain("6K/step · 1 step<");
	expect(
		renderToStaticMarkup(<SessionStepsLine contextTokens={18000} steps={3} />),
	).toContain("6K/step · 3 steps<");
});
