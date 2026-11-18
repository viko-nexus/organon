import { describe, expect, it } from "bun:test";
import { projectToLink } from "./projectToLink";

const MARTEN = { id: "p-marten", repositoryFullName: "OrganonAI/marten" };

describe("projectToLink", () => {
	it("links the project when the environment opens on its repository", () => {
		expect(projectToLink(MARTEN, "organonai/Marten")).toBe("p-marten");
	});

	it("does not link a project to another repository's environment", () => {
		expect(projectToLink(MARTEN, "OrganonAI/roster")).toBeNull();
	});

	it("does not link a project without a repository", () => {
		expect(
			projectToLink(
				{ id: "p-1", repositoryFullName: null },
				"OrganonAI/roster",
			),
		).toBeNull();
	});
});
