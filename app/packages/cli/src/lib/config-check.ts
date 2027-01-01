import { readFileSync } from "node:fs";
import type { OrganonConfig } from "./config";

// `settings get/set` validates at write time; config.json is plain JSON a
// person can hand-edit or a restore can truncate, so it is checked on read.

export interface ConfigCheckIssue {
	severity: "error" | "warning";
	message: string;
}

export interface ConfigCheckResult {
	path: string;
	exists: boolean;
	valid: boolean;
	loggedIn: boolean;
	issues: ConfigCheckIssue[];
}

interface FieldCheck {
	issues: ConfigCheckIssue[];
	/** Whether the field, as written, logs the CLI in. */
	credential: boolean;
}

const error = (message: string): ConfigCheckIssue => ({
	severity: "error",
	message,
});
const warning = (message: string): ConfigCheckIssue => ({
	severity: "warning",
	message,
});

function isPlainObject(value: unknown): value is Record<string, unknown> {
	return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isNonEmptyString(value: unknown): value is string {
	return typeof value === "string" && value.trim().length > 0;
}

function checkApiKey(value: unknown): FieldCheck {
	if (!isNonEmptyString(value)) {
		return {
			issues: [error("`apiKey` must be a non-empty string")],
			credential: false,
		};
	}
	return {
		issues: value.startsWith("sk_")
			? []
			: [
					warning(
						"`apiKey` does not look like a Organon API key (expected an sk_ prefix)",
					),
				],
		credential: true,
	};
}

function checkOrganizationId(value: unknown): FieldCheck {
	return {
		issues: isNonEmptyString(value)
			? []
			: [error("`organizationId` must be a non-empty string")],
		credential: false,
	};
}

// Exhaustive over OrganonConfig: a field added to the type does not compile
// here until it has a check, and a check for a removed field is an excess key.
const CHECKS: {
	[K in keyof OrganonConfig]-?: (value: unknown) => FieldCheck;
} = {
	apiKey: checkApiKey,
	organizationId: checkOrganizationId,
};

function isKnownKey(key: string): key is keyof OrganonConfig {
	return Object.hasOwn(CHECKS, key);
}

/** `raw` is the file's text, or undefined when there is no file. */
export function checkConfig(
	raw: string | undefined,
	path: string,
): ConfigCheckResult {
	if (raw === undefined) {
		return { path, exists: false, valid: true, loggedIn: false, issues: [] };
	}
	const invalid = (issue: ConfigCheckIssue): ConfigCheckResult => ({
		path,
		exists: true,
		valid: false,
		loggedIn: false,
		issues: [issue],
	});

	let parsed: unknown;
	try {
		parsed = JSON.parse(raw);
	} catch (cause) {
		const detail = cause instanceof Error ? cause.message : String(cause);
		return invalid(error(`Invalid JSON: ${detail}`));
	}
	if (!isPlainObject(parsed)) {
		return invalid(error("Top-level value must be a JSON object"));
	}

	const issues: ConfigCheckIssue[] = [];
	let loggedIn = false;
	for (const [key, value] of Object.entries(parsed)) {
		if (!isKnownKey(key)) {
			issues.push(
				warning(`Unknown key "${key}" (this CLI version ignores it)`),
			);
			continue;
		}
		const field = CHECKS[key](value);
		issues.push(...field.issues);
		loggedIn ||= field.credential;
	}
	if (!loggedIn && parsed.apiKey === undefined) {
		issues.push(warning("No `apiKey`: this file holds no login"));
	}

	return {
		path,
		exists: true,
		valid: !issues.some((issue) => issue.severity === "error"),
		loggedIn,
		issues,
	};
}

export function checkConfigFile(path: string): ConfigCheckResult {
	let raw: string | undefined;
	try {
		raw = readFileSync(path, "utf-8");
	} catch (cause) {
		if ((cause as NodeJS.ErrnoException).code !== "ENOENT") {
			const detail = cause instanceof Error ? cause.message : String(cause);
			return {
				path,
				exists: true,
				valid: false,
				loggedIn: false,
				issues: [error(`Could not read the file: ${detail}`)],
			};
		}
	}
	return checkConfig(raw, path);
}
