import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { SubagentStepsLine } from "./SubagentStepsLine";

test("says step for one sub-agent step and steps for more", () => {
	expect(
		renderToStaticMarkup(<SubagentStepsLine steps={1} percent={4} />),
	).toContain("Sub-agents: 1 step (4%)");
	expect(
		renderToStaticMarkup(<SubagentStepsLine steps={3} percent={12} />),
	).toContain("Sub-agents: 3 steps (12%)");
});
