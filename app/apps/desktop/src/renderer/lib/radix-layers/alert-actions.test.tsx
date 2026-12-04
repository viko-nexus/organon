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

for (const outcome of ["resolve", "reject"] as const) {
	test(`an old ${outcome} cannot close or unlock a newer pending alert`, async () => {
		const first = deferred();
		const second = deferred();
		const firstDismiss = mock(() => {});
		const secondDismiss = mock(() => {});
		render(<Alerter />);
		const page = within(document.body);
		await act(async () => {
			alert({
				title: "First file",
				description: "First save is pending.",
				onDismiss: firstDismiss,
				actions: [{ label: "Save first", onClick: () => first.promise }],
			});
		});
		await act(async () => {
			fireEvent.click(page.getByRole("button", { name: "Save first" }));
		});
		await act(async () => {
			alert({
				title: "Second file",
				description: "The latest request owns this dialog.",
				onDismiss: secondDismiss,
				actions: [{ label: "Save second", onClick: () => second.promise }],
			});
		});
		await act(async () => {
			fireEvent.click(page.getByRole("button", { name: "Save second" }));
		});
		await act(async () => {
			if (outcome === "reject") first.reject(new Error("old save failed"));
			else first.resolve();
		});
		expect(page.queryByRole("dialog")).not.toBeNull();
		expect(page.getByRole("heading", { name: "Second file" })).not.toBeNull();
		expect(
			page.getByRole("button", { name: "Loading..." }).hasAttribute("disabled"),
		).toBe(true);
		expect(firstDismiss).toHaveBeenCalledTimes(1);
		expect(secondDismiss).not.toHaveBeenCalled();
		await act(async () => second.resolve());
		expect(page.queryByRole("dialog")).toBeNull();
	});
}

test("replacing a confirmation without an action resolves its dismissal", async () => {
	const onDismiss = mock(() => {});
	render(<Alerter />);
	await act(async () => {
		alert({
			title: "First",
			description: "Pending choice.",
			actions: [],
			onDismiss,
		});
		alert({ title: "Second", description: "Latest choice.", actions: [] });
	});
	expect(onDismiss).toHaveBeenCalledTimes(1);
	expect(
		within(document.body).getByRole("heading", { name: "Second" }),
	).not.toBeNull();
});

function deferred() {
	let resolve!: () => void;
	let reject!: (error: Error) => void;
	const promise = new Promise<void>((done, fail) => {
		resolve = done;
		reject = fail;
	});
	return { promise, resolve, reject };
}

test("a completed alert is not dismissed again when another opens", async () => {
	const onDismiss = mock(() => {});
	render(<Alerter />);
	const page = within(document.body);
	await act(async () => {
		alert({
			title: "First",
			description: "Complete normally.",
			onDismiss,
			actions: [{ label: "Done" }],
		});
	});
	await act(async () =>
		fireEvent.click(page.getByRole("button", { name: "Done" })),
	);
	await act(async () => {
		alert({ title: "Second", description: "Another alert.", actions: [] });
	});
	expect(onDismiss).not.toHaveBeenCalled();
});

test("pending alert ownership changes even when the same options object is reused", async () => {
	const save = deferred();
	const onDismiss = mock(() => {});
	const options = {
		title: "Same title",
		description: "Same options.",
		onDismiss,
		actions: [{ label: "Save", onClick: () => save.promise }],
	};
	render(<Alerter />);
	const page = within(document.body);
	await act(async () => {
		alert(options);
	});
	await act(async () =>
		fireEvent.click(page.getByRole("button", { name: "Save" })),
	);
	await act(async () => {
		alert(options);
	});
	await act(async () => save.resolve());
	expect(page.queryByRole("dialog")).not.toBeNull();
	expect(
		page.getByRole("button", { name: "Save" }).hasAttribute("disabled"),
	).toBe(false);
	expect(onDismiss).toHaveBeenCalledTimes(1);
});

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

test("a failed current action re-enables its dialog and permits dismissal", async () => {
	const onDismiss = mock(() => {});
	render(<Alerter />);
	const page = within(document.body);
	await act(async () => {
		alert({
			title: "Failed save",
			description: "Retry or cancel.",
			onDismiss,
			actions: [
				{
					label: "Save",
					onClick: async () => {
						throw new Error("disk unavailable");
					},
				},
			],
		});
	});
	await act(async () =>
		fireEvent.click(page.getByRole("button", { name: "Save" })),
	);
	expect(
		page.getByRole("button", { name: "Save" }).hasAttribute("disabled"),
	).toBe(false);
	await act(async () =>
		fireEvent.keyDown(page.getByRole("dialog"), { key: "Escape" }),
	);
	expect(page.queryByRole("dialog")).toBeNull();
	expect(onDismiss).toHaveBeenCalledTimes(1);
});

test("a replacement resets the checkbox and passes its own checked value", async () => {
	const action = mock((_context: { checkboxChecked: boolean }) => {});
	render(<Alerter />);
	const page = within(document.body);
	await act(async () => {
		alert({
			title: "First checkbox",
			description: "Checked by default.",
			checkbox: { label: "Remember", defaultChecked: true },
			actions: [],
		});
	});
	expect(page.getByRole("checkbox").getAttribute("data-state")).toBe("checked");
	await act(async () => {
		alert({
			title: "Second checkbox",
			description: "Unchecked by default.",
			checkbox: { label: "Remember" },
			actions: [{ label: "Continue", onClick: action }],
		});
	});
	expect(page.getByRole("checkbox").getAttribute("data-state")).toBe(
		"unchecked",
	);
	await act(async () =>
		fireEvent.click(page.getByRole("button", { name: "Continue" })),
	);
	expect(action).toHaveBeenCalledWith({ checkboxChecked: false });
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
