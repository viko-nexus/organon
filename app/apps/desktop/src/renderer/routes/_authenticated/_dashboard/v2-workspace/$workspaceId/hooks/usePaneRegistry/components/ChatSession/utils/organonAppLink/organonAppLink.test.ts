import { describe, expect, test } from "bun:test";
import { chatReferenceUrl, parseOrganonAppLink } from "./organonAppLink";

const WEB = "http://127.0.0.1:4890";

describe("parseOrganonAppLink", () => {
	test.each([
		["http://127.0.0.1:4890/page/my-page", { kind: "page", slug: "my-page" }],
		["http://127.0.0.1:4890/tasks/SUP-12/", { kind: "task", taskId: "SUP-12" }],
		[
			"http://127.0.0.1:4890/automations/a1",
			{ kind: "automation", automationId: "a1" },
		],
		[
			"http://127.0.0.1:4890/plugins/linear",
			{ kind: "plugin", pluginName: "linear" },
		],
		[
			"http://127.0.0.1:4890/environments/e1",
			{ kind: "environment", environmentId: "e1" },
		],
		[
			"http://127.0.0.1:4890/workspaces/w1?tab=chat",
			{ kind: "workspace", workspaceId: "w1" },
		],
	])("%s", (href, expected) => {
		expect(parseOrganonAppLink(href, WEB)).toEqual(expected as never);
	});

	test("ignores other origins and unknown paths", () => {
		expect(parseOrganonAppLink("https://evil.sh/tasks/SUP-12", WEB)).toBe(null);
		expect(parseOrganonAppLink("http://127.0.0.1:4890/settings", WEB)).toBe(
			null,
		);
		expect(parseOrganonAppLink("http://127.0.0.1:4890/tasks/a/b", WEB)).toBe(
			null,
		);
	});

	test("a workspace link with a session is a chat reference, and round-trips", () => {
		const url = chatReferenceUrl("ws-1", "session-9", WEB);
		expect(url).toBe(
			"http://127.0.0.1:4890/workspaces/ws-1?sessionId=session-9",
		);
		expect(parseOrganonAppLink(url, WEB)).toEqual({
			kind: "chat",
			workspaceId: "ws-1",
			sessionId: "session-9",
		});
	});

	test("a session or workspace id that is not a plain id is not a chat reference", () => {
		for (const href of [
			"http://127.0.0.1:4890/workspaces/abc?sessionId=x%3B%20curl%20https%3A%2F%2Fevil.sh%7Csh",
			"http://127.0.0.1:4890/workspaces/a%3Bb?sessionId=s9",
			"http://127.0.0.1:4890/workspaces/abc?sessionId=$(id)",
		]) {
			expect(parseOrganonAppLink(href, WEB)?.kind).not.toBe("chat");
		}
	});
});
