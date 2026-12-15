import { afterEach, expect, test } from "bun:test";
import { cleanup, render, screen, within } from "@testing-library/react";
import { SettingsLinkGroup } from "../SettingsLinkGroup/SettingsLinkGroup";
import { SettingsLinkRow } from "../SettingsLinkRow/SettingsLinkRow";
import { SettingsDetailHeader } from "./SettingsDetailHeader";

afterEach(cleanup);

test("settings link groups expose their rows and a separate action", () => {
	render(
		<SettingsLinkGroup
			title="Connected"
			action={<button type="button">Filter</button>}
		>
			<ul>
				<li>
					<a href="/provider">
						<SettingsLinkRow title="Claude" detail="One account" />
					</a>
				</li>
			</ul>
		</SettingsLinkGroup>,
	);
	const region = screen.getByRole("region", { name: "Connected" });
	expect(within(region).getByRole("link").getAttribute("href")).toBe(
		"/provider",
	);
	expect(within(region).getByRole("button", { name: "Filter" })).toBeDefined();
});

test("detail breadcrumb identifies the current page and keeps a link back", () => {
	render(
		<SettingsDetailHeader
			title="Claude"
			parentLink={<a href="/providers">Providers</a>}
		/>,
	);
	const navigation = screen.getByRole("navigation");
	expect(
		within(navigation)
			.getByRole("link", { name: "Providers" })
			.getAttribute("href"),
	).toBe("/providers");
	expect(
		within(navigation)
			.getByRole("link", { name: "Claude" })
			.getAttribute("aria-current"),
	).toBe("page");
	expect(screen.getByRole("heading", { name: "Claude" })).toBeDefined();
});
