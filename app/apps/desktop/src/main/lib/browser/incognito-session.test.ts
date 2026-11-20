import { describe, expect, test } from "bun:test";
import { EventEmitter } from "node:events";
import { trackIncognitoGuests } from "./incognito-session";

type FakeContents = EventEmitter & { incognito: boolean };

function setup() {
	const created = new EventEmitter();
	let clears = 0;
	trackIncognitoGuests({
		isIncognito: (contents) => (contents as FakeContents).incognito,
		clear: async () => {
			clears += 1;
		},
		onContentsCreated: (listener) =>
			created.on("created", (contents) => listener(contents)),
	});
	const open = (incognito: boolean): FakeContents => {
		const contents = Object.assign(new EventEmitter(), { incognito });
		created.emit("created", contents);
		return contents;
	};
	return { open, clears: () => clears };
}

describe("trackIncognitoGuests", () => {
	test("wipes the incognito session when its last page closes", () => {
		const { open, clears } = setup();
		const first = open(true);
		const second = open(true);

		first.emit("destroyed");
		expect(clears()).toBe(0);

		second.emit("destroyed");
		expect(clears()).toBe(1);
	});

	test("ignores pages in other sessions", () => {
		const { open, clears } = setup();
		const normal = open(false);
		const incognito = open(true);

		normal.emit("destroyed");
		expect(clears()).toBe(0);
		incognito.emit("destroyed");
		expect(clears()).toBe(1);
	});

	test("counts again after a wipe", () => {
		const { open, clears } = setup();
		open(true).emit("destroyed");
		const next = open(true);
		expect(clears()).toBe(1);

		next.emit("destroyed");
		expect(clears()).toBe(2);
	});
});
