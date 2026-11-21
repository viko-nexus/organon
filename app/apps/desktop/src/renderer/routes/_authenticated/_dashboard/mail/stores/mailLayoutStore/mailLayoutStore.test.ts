import { beforeEach, describe, expect, test } from "bun:test";
import { useMailLayoutStore } from "./mailLayoutStore";

const KEY = "mail-layout";

describe("mailLayoutStore filter and sort", () => {
	beforeEach(() => {
		localStorage.removeItem(KEY);
		useMailLayoutStore.setState({ filter: "all", sort: "newest" });
	});

	test("saves the chosen filter and sort", () => {
		useMailLayoutStore.getState().setFilter("unread");
		useMailLayoutStore.getState().setSort("sender");
		const saved = JSON.parse(localStorage.getItem(KEY) ?? "{}");
		expect(saved.state.filter).toBe("unread");
		expect(saved.state.sort).toBe("sender");
	});

	test("restores a saved filter and sort", async () => {
		localStorage.setItem(
			KEY,
			JSON.stringify({
				state: { filter: "flagged", sort: "oldest" },
				version: 1,
			}),
		);
		await useMailLayoutStore.persist.rehydrate();
		expect(useMailLayoutStore.getState().filter).toBe("flagged");
		expect(useMailLayoutStore.getState().sort).toBe("oldest");
	});

	test("ignores a saved value it does not know", async () => {
		localStorage.setItem(
			KEY,
			JSON.stringify({
				state: { filter: "spam", sort: 3, listWidth: 400 },
				version: 1,
			}),
		);
		await useMailLayoutStore.persist.rehydrate();
		const state = useMailLayoutStore.getState();
		expect(state.filter).toBe("all");
		expect(state.sort).toBe("newest");
		expect(state.listWidth).toBe(400);
	});
});
