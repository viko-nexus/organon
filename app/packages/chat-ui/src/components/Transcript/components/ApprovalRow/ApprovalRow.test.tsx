import { afterEach, expect, test } from "bun:test";
import type { ApprovalRequest, ToolCall } from "@organon/chat/protocol";
import { cleanup, fireEvent, render } from "@testing-library/react";
import { TEST_CHAT_HOST } from "../../../../test-utils/TestChatHostProvider";
import { ChatHostProvider } from "../../../ChatHost";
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

function row(
	item: ApprovalRequest,
	target: ToolCall,
	{ toolsLook = false, onRespond = () => {} } = {},
) {
	return render(
		<ChatHostProvider
			host={{
				...TEST_CHAT_HOST,
				useChatLook: (part) => toolsLook && part === "tools",
			}}
		>
			<ApprovalRow
				afterTarget
				item={item}
				onRespond={onRespond}
				target={target}
			/>
		</ChatHostProvider>,
	);
}

const command: ToolCall = { ...planCall, toolKind: "execute", content: [] };
const commandApproval: ApprovalRequest = { ...approval, title: "rm -rf build" };

for (const toolsLook of [false, true]) {
	const look = toolsLook ? "with the tools look" : "without the tools look";

	test(`a pending command shows its full text and answers ${look}`, () => {
		const answers: unknown[] = [];
		const view = row(commandApproval, command, {
			toolsLook,
			onRespond: (_id: string, decision: unknown) => answers.push(decision),
		});
		expect(view.container.querySelector("pre")?.textContent).toBe(
			"rm -rf build",
		);
		fireEvent.click(view.getByRole("button", { name: "Allow" }));
		expect(answers).toEqual([{ type: "accept" }]);
	});

	test(`an answered approval names its decision ${look}`, () => {
		const view = row(
			{ ...commandApproval, status: "answered", decision: { type: "decline" } },
			command,
			{ toolsLook },
		);
		expect(view.container.textContent).toContain("Denied");
		expect(view.queryByRole("button")).toBeNull();
	});
}

test("the tools look puts the buttons on the question's line", () => {
	const header = (toolsLook: boolean) => {
		const view = row(commandApproval, command, { toolsLook });
		return view
			.getByText("Run this command?")
			.parentElement?.contains(view.getByRole("button", { name: "Allow" }));
	};
	expect(header(false)).toBe(false);
	cleanup();
	expect(header(true)).toBe(true);
});

test("the tools look draws an answered approval as a plain line", () => {
	const answered: ApprovalRequest = {
		...commandApproval,
		status: "answered",
		decision: { type: "accept" },
	};
	const off = row(answered, command).container;
	expect(off.querySelector('[data-slot="badge"]')).not.toBeNull();
	cleanup();
	const on = row(answered, command, { toolsLook: true }).container;
	expect(on.querySelector('[data-slot="badge"]')).toBeNull();
	expect(on.firstElementChild?.className).not.toContain("border");
});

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
