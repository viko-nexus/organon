import { describe, expect, mock, test } from "bun:test";
import { fireEvent, render, screen } from "@testing-library/react";
import type { MailAccount } from "shared/mail/settings";
import { MailInboxShortcuts } from "./MailInboxShortcuts";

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

describe("MailInboxShortcuts", () => {
	test("lists each account's inbox with its unread count and opens it", () => {
		const onSelect = mock();
		render(
			<MailInboxShortcuts
				accounts={[
					account("work", "eko@chronicle.rip"),
					account("home", "eksant@gmail.com"),
				]}
				avatars={{}}
				unread={{ work: 2 }}
				onSelect={onSelect}
			/>,
		);
		const work = screen.getByRole("button", { name: /eko@chronicle\.rip/ });
		expect(work.textContent).toContain("2");
		expect(
			screen.getByRole("button", { name: /eksant@gmail\.com/ }).textContent,
		).not.toMatch(/\d/);
		fireEvent.click(work);
		expect(onSelect).toHaveBeenCalledWith("work", "INBOX");
	});
});
