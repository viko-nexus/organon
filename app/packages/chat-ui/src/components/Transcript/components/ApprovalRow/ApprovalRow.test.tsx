import { afterEach, expect, test } from "bun:test";
import type { ApprovalRequest, ToolCall } from "@organon/chat/protocol";
import { cleanup, render } from "@testing-library/react";
import { ApprovalRow } from "./ApprovalRow";

afterEach(cleanup);

const planCall: ToolCall = {
	id: "call-1",
	kind: "tool_call",
	title: "Approve Plan",
	toolKind: "other",
	toolName: "ExitPlanMode",
	status: "running",
	startedAtMs: 1,
	content: [{ type: "text", text: "## Steps\n\nAdd a **greeting** file." }],
};
const approval: ApprovalRequest = {
	id: "approval:call-1",
	kind: "approval_request",
	targetItemId: "call-1",
	title: "Approve Plan",
	status: "pending",
	startedAtMs: 2,
};

function row(item: ApprovalRequest, target: ToolCall) {
	return render(
		<ApprovalRow
			afterTarget
			item={item}
			onRespond={() => {}}
			target={target}
		/>,
	);
}

test("a plan waiting for approval is readable in the card", () => {
	const view = row(approval, planCall);
	expect(view.getByRole("heading", { name: "Steps" })).toBeTruthy();
	expect(view.container.textContent).toContain("Add a greeting file.");
});

test("an answered plan leaves the card", () => {
	const view = row(
		{ ...approval, status: "answered", decision: { type: "accept" } },
		planCall,
	);
	expect(view.container.textContent).not.toContain("greeting");
});

test("a command's text is not added to its card", () => {
	const view = row(approval, { ...planCall, toolKind: "execute" });
	expect(view.container.textContent).not.toContain("greeting");
});
