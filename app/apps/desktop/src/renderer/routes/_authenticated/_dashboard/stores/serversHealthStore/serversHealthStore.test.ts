import { describe, expect, test } from "bun:test";
import { serversAttention, useServersHealth } from "./serversHealthStore";

describe("serversAttention", () => {
	test("counts servers that are not healthy, without the ones still reading", () => {
		expect(serversAttention({ a: "ok", b: "warning", c: "unknown" })).toEqual({
			count: 1,
			critical: false,
		});
	});

	test("flags a critical server", () => {
		expect(serversAttention({ a: "critical", b: "attention" })).toEqual({
			count: 2,
			critical: true,
		});
	});
});

describe("useServersHealth", () => {
	test("keeps only the servers still shown", () => {
		const { set, retain } = useServersHealth.getState();
		set("a", "critical");
		set("b", "ok");
		retain(["b"]);
		expect(useServersHealth.getState().byAlias).toEqual({ b: "ok" });
	});
});
