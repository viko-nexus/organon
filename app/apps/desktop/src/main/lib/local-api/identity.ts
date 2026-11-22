import { randomBytes, randomUUID } from "node:crypto";
import { chmodSync, existsSync, readFileSync, writeFileSync } from "node:fs";
import { userInfo } from "node:os";
import { join } from "node:path";

/**
 * The one local user and organization Organon runs as. Created on first
 * launch and kept in the app home, so ids and the session token stay stable
 * across launches.
 */
export interface LocalIdentity {
	userId: string;
	userName: string;
	userEmail: string;
	organizationId: string;
	organizationName: string;
	organizationSlug: string;
	teamId: string;
	memberId: string;
	sessionId: string;
	token: string;
	jwtSecret: string;
	createdAt: string;
	/** Null until the onboarding screens finish; a fresh install shows them once. */
	onboardedAt?: string | null;
	experimentalChat?: boolean;
	locale?: string | null;
	/** The user's picture as a small data URL; null until one is chosen. */
	userImage?: string | null;
}

const IDENTITY_FILE = "local-identity.json";

function isIdentity(value: unknown): value is LocalIdentity {
	if (!value || typeof value !== "object") return false;
	const v = value as Record<string, unknown>;
	return [
		"userId",
		"userName",
		"userEmail",
		"organizationId",
		"organizationName",
		"organizationSlug",
		"teamId",
		"memberId",
		"sessionId",
		"token",
		"jwtSecret",
		"createdAt",
	].every((key) => typeof v[key] === "string" && v[key] !== "");
}

function localUserName(): string {
	try {
		return userInfo().username || "owner";
	} catch {
		return "owner";
	}
}

export function createLocalIdentity(): LocalIdentity {
	const name = localUserName();
	return {
		userId: randomUUID(),
		userName: name,
		userEmail: `${name}@organon.localhost`,
		organizationId: randomUUID(),
		organizationName: "Organon",
		organizationSlug: "organon",
		teamId: randomUUID(),
		memberId: randomUUID(),
		sessionId: randomUUID(),
		token: randomBytes(32).toString("base64url"),
		jwtSecret: randomBytes(32).toString("base64url"),
		createdAt: new Date().toISOString(),
		onboardedAt: null,
		experimentalChat: false,
		locale: null,
	};
}

export function saveLocalIdentity(
	homeDir: string,
	identity: LocalIdentity,
): void {
	const file = join(homeDir, IDENTITY_FILE);
	writeFileSync(file, `${JSON.stringify(identity, null, 2)}\n`, {
		mode: 0o600,
	});
	chmodSync(file, 0o600);
}

export function loadOrCreateLocalIdentity(homeDir: string): LocalIdentity {
	const file = join(homeDir, IDENTITY_FILE);
	if (existsSync(file)) {
		try {
			const parsed: unknown = JSON.parse(readFileSync(file, "utf8"));
			if (isIdentity(parsed)) return parsed;
			console.warn("[local-api] identity file is invalid; creating a new one");
		} catch (error) {
			console.warn("[local-api] could not read identity file:", error);
		}
	}
	const identity = createLocalIdentity();
	saveLocalIdentity(homeDir, identity);
	return identity;
}
