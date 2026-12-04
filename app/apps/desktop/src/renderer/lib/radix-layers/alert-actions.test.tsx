import { afterEach, expect, mock, test } from "bun:test";

(
	globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }
).IS_REACT_ACT_ENVIRONMENT = true;

const { act, cleanup, fireEvent, render, within } = await import(
	"@testing-library/react"
);
const { Alerter, alert } = await import(
	"../../../../../../packages/ui/src/atoms/Alert/Alert"
);

afterEach(cleanup);

function deferred() {
	let resolve!: () => void;
	const promise = new Promise<void>((done) => {
		resolve = done;
	});
	return { promise, resolve };
}

test("Escape cannot dismiss an alert while its save action is pending", async () => {
	const save = deferred();
	const onDismiss = mock(() => {});
	render(<Alerter />);
	await act(async () => {
		alert({
			title: "Save edited file?",
			description: "Keep the editor protected until saving finishes.",
			onDismiss,
			actions: [{ label: "Save", onClick: () => save.promise }],
		});
	});
	const page = within(document.body);
	await act(async () => {
		fireEvent.click(page.getByRole("button", { name: "Save" }));
	});
	await act(async () => {
		fireEvent.keyDown(page.getByRole("dialog"), { key: "Escape" });
	});
	expect(page.queryByRole("dialog")).not.toBeNull();
	expect(onDismiss).not.toHaveBeenCalled();
	await act(async () => save.resolve());
	expect(page.queryByRole("dialog")).toBeNull();
});

test("Escape dismisses an alert before an action starts", async () => {
	const onDismiss = mock(() => {});
	render(<Alerter />);
	await act(async () => {
		alert({
			title: "Save edited file?",
			description: "Dismiss without saving.",
			onDismiss,
			actions: [{ label: "Save" }],
		});
	});
	await act(async () => {
		fireEvent.keyDown(within(document.body).getByRole("dialog"), {
			key: "Escape",
		});
	});
	expect(onDismiss).toHaveBeenCalledTimes(1);
	expect(within(document.body).queryByRole("dialog")).toBeNull();
});
