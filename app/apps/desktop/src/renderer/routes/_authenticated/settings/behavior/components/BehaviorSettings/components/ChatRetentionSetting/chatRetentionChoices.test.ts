import { describe, expect, test } from "bun:test";
import {
	CHAT_RETENTION_CHOICES,
	chatRetentionLabel,
} from "./chatRetentionChoices";

describe("chat retention choices", () => {
	test("offers the periods the host accepts, three months first by default", () => {
		expect(CHAT_RETENTION_CHOICES).toEqual([30, 90, 180, 365, 0]);
	});

	test("names each period, with 0 as forever", () => {
		expect(CHAT_RETENTION_CHOICES.map(chatRetentionLabel)).toEqual([
			"1 month",
			"3 months",
			"6 months",
			"1 year",
			"Forever",
		]);
	});
});
