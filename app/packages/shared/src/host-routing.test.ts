import { describe, expect, test } from "bun:test";
import { buildUpstreamHeaders } from "./host-routing";

describe("buildUpstreamHeaders", () => {
	test("stamps the verified user id and drops host/authorization", () => {
		const headers = buildUpstreamHeaders(
			new Headers({
				host: "relay.example",
				authorization: "Bearer user-jwt",
				"content-type": "application/json",
				"x-organon-client-machine-id": "machine-b",
			}),
			"user-1",
		);

		expect(headers).toEqual({
			"content-type": "application/json",
			"x-organon-client-machine-id": "machine-b",
			"x-organon-user-id": "user-1",
		});
	});

	test("overwrites a client-supplied user id — only the JWT names the caller", () => {
		const headers = buildUpstreamHeaders(
			new Headers({ "X-Organon-User-Id": "someone-else" }),
			"user-1",
		);

		expect(headers["x-organon-user-id"]).toBe("user-1");
	});

	test("a cloud workspace's credential never reaches the host", () => {
		const headers = buildUpstreamHeaders(
			new Headers({ "x-organon-sandbox-credential": "ws-1.secret" }),
			"user-1",
		);

		expect(headers).toEqual({ "x-organon-user-id": "user-1" });
	});
});
