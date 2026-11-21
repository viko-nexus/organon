import { describe, expect, mock, test } from "bun:test";
import { fireEvent, render, screen } from "@testing-library/react";
import type { MailAccount } from "shared/mail/settings";
import { MailAccountStrip } from "./MailAccountStrip";

const server = { host: "imap.example.com", port: 993, secure: true };
const account = (id: string, email: string): MailAccount => ({
	id,
	email,
	name: "",
	provider: "gmail",
	username: email,
	imap: server,
	smtp: server,
});
const accounts = [
	account("work", "eko@chronicle.rip"),
	account("home", "eksant@gmail.com"),
];

function renderStrip(
	overrides: Partial<Parameters<typeof MailAccountStrip>[0]> = {},
) {
	const props = {
		accounts,
		avatars: {},
		unread: { total: 9, byAccount: { work: 2, home: 7 } },
		problems: {},
		selectedAccountId: "home",
		onSelect: mock(),
		onAdd: mock(),
		onSettings: mock(),
		...overrides,
	};
	render(<MailAccountStrip {...props} />);
	return props;
}

describe("MailAccountStrip", () => {
	test("shows all inboxes and each account with its unread count", () => {
		renderStrip();
		expect(
			screen.getByRole("button", { name: "All inboxes, 9 unread" }),
		).toBeTruthy();
		expect(
			screen.getByRole("button", { name: "eko@chronicle.rip, 2 unread" }),
		).toBeTruthy();
		const home = screen.getByRole("button", {
			name: "eksant@gmail.com, 7 unread",
		});
		expect(home.getAttribute("aria-current")).toBe("page");
	});

	test("selects an account, all inboxes, adds an account and opens settings", () => {
		const props = renderStrip();
		fireEvent.click(
			screen.getByRole("button", { name: "eko@chronicle.rip, 2 unread" }),
		);
		expect(props.onSelect).toHaveBeenLastCalledWith("work");
		fireEvent.click(
			screen.getByRole("button", { name: "All inboxes, 9 unread" }),
		);
		expect(props.onSelect).toHaveBeenLastCalledWith(null);
		fireEvent.click(screen.getByRole("button", { name: "Add account" }));
		expect(props.onAdd).toHaveBeenCalledTimes(1);
		fireEvent.click(screen.getByRole("button", { name: "Mail settings" }));
		expect(props.onSettings).toHaveBeenCalledTimes(1);
	});

	test("marks an account that cannot connect", () => {
		renderStrip({
			unread: { total: 0, byAccount: {} },
			problems: { work: "Invalid credentials" },
		});
		const work = screen.getByRole("button", { name: "eko@chronicle.rip" });
		expect(work.querySelector("[data-problem]")).toBeTruthy();
		expect(
			screen
				.getByRole("button", { name: "eksant@gmail.com" })
				.querySelector("[data-problem]"),
		).toBeNull();
	});
});
