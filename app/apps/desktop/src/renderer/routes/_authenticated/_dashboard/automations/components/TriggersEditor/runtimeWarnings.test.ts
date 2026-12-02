import { describe, expect, test } from "bun:test";
import { collectRuntimeWarnings } from "./runtimeWarnings";

/**
 * What the editor says under the rows. Organon's automations take Scheduled
 * triggers only, so the plan is the one thing that can stop a row.
 */

const scheduleRow = {
	id: "t8",
	config: {
		kind: "schedule" as const,
		rrule: "FREQ=HOURLY",
		dtstart: "2026-01-01T00:00:00.000Z",
		timezone: "UTC",
	},
};

describe("a schedule", () => {
	test("earns no warning on a paid plan", () => {
		expect(collectRuntimeWarnings([scheduleRow] as never, {}, "pro")).toEqual(
			[],
		);
	});

	// Automations are Pro as a whole, so a downgraded org's schedules stop too.
	test("names Pro on a free plan", () => {
		expect(collectRuntimeWarnings([scheduleRow] as never, {}, "free")).toEqual([
			"Scheduled triggers require the Pro plan.",
		]);
	});

	// Two rows with the same reason earn one sentence.
	test("says a shared warning once", () => {
		expect(
			collectRuntimeWarnings(
				[scheduleRow, { ...scheduleRow, id: "t9" }] as never,
				{},
				"free",
			),
		).toHaveLength(1);
	});
});
