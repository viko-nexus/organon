import { describe, expect, test } from "bun:test";
import { labelText, triggerEventLabel } from "./eventLabel";
import { scheduleProvider } from "./schedule/schedule";

/**
 * What a row calls itself when its sentence is not worth showing. The name is
 * read off the provider's own Add Trigger menu, or falls back to the provider.
 */
describe("triggerEventLabel", () => {
	test("falls back to the provider for a config with no event at all", () => {
		expect(
			triggerEventLabel(
				scheduleProvider as never,
				{ kind: "schedule" } as never,
			),
		).toBe(labelText(scheduleProvider.label));
	});
});
