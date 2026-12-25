import { afterEach, expect, test } from "bun:test";

const { act, cleanup, render, screen } = await import("@testing-library/react");
const { ModelPicker } = await import("./ModelPicker");

afterEach(cleanup);

test("distinguishes the provider's Agent option from Organon profiles", async () => {
	await act(async () => {
		render(
			<ModelPicker
				isDark={false}
				open
				onOpenChange={() => {}}
				onSelect={() => {}}
				configOptions={[
					{
						id: "agent",
						label: "Agent",
						currentValue: "default",
						options: [{ id: "default", label: "Default" }],
					},
					{
						id: "provider-setting",
						label: "Other option",
						options: [{ id: "default", label: "Default" }],
					},
				]}
			/>,
		);
	});
	expect(
		screen.getByRole("menuitem", { name: "Provider agent Default" }),
	).toBeDefined();
	expect(screen.getByRole("menuitem", { name: "Other option" })).toBeDefined();
});
