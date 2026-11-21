import { describe, expect, test } from "bun:test";
import { fireEvent, render, screen } from "@testing-library/react";
import { PasswordInput } from "./PasswordInput";

describe("PasswordInput", () => {
	test("hides the password until the eye button is pressed", () => {
		render(<PasswordInput aria-label="Password" defaultValue="secret" />);
		const input = screen.getByLabelText("Password") as HTMLInputElement;
		expect(input.type).toBe("password");
		fireEvent.click(screen.getByRole("button", { name: "Show password" }));
		expect(input.type).toBe("text");
		fireEvent.click(screen.getByRole("button", { name: "Hide password" }));
		expect(input.type).toBe("password");
	});
});
