import { describe, expect, test } from "bun:test";
import { checkGithubStarred, starGithubRepo } from "./index";

describe("github-star", () => {
	test("never calls GitHub", async () => {
		expect(await checkGithubStarred()).toBe("unknown");
		expect(await starGithubRepo()).toBe(false);
	});
});
