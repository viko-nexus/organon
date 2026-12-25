import { expect, test } from "bun:test";
import { nextTerminalsEnv } from "main/lib/next-front-door/next-front-door";
import { useLiveModelOptionsStore } from "./store";

const frontDoorEnv = nextTerminalsEnv({
	frontDoor: true,
	homeDir: "/home/.organon",
	hostScript: "/app.asar/dist/main/host-service.js",
	exists: () => false,
});

// Phase 23 step 1d-4c: with the picker on and the Rust check off, a Fast pick is dropped
// without a word, so the picker and the front door's flag go on, and off, together.
test("the live picker and the front door's live launch check are on together", () => {
	expect(useLiveModelOptionsStore.getInitialState().enabled).toBe(true);
	expect(frontDoorEnv.ORGANON_NEXT_LIVE_LAUNCH_OPTIONS).toBe("1");
});

test("a picker saved off stays off", () => {
	const merge = useLiveModelOptionsStore.persist.getOptions().merge;
	const merged = merge?.(
		{ enabled: false },
		useLiveModelOptionsStore.getInitialState(),
	) as ReturnType<typeof useLiveModelOptionsStore.getState>;
	expect(merged.enabled).toBe(false);
});
