import { execFileSync } from "node:child_process";
import { createRequire } from "node:module";
import { join } from "node:path";

/**
 * A self-signed code signing certificate in the login keychain. Signing with it
 * gives every build the same designated requirement (identifier + certificate),
 * so the keychain keeps trusting new builds; an ad-hoc signature identifies only
 * one build, and macOS asks for the keychain password after each install.
 */
export const LOCAL_SIGNING_NAME = "Organon Local Signing";

/** The certificate's SHA-1 in `security find-identity` output, trusted or not. */
export function localSigningIdentity(
	findIdentityOutput: string,
): string | null {
	for (const line of findIdentityOutput.split("\n")) {
		const match = /^\s*\d+\)\s+([0-9A-F]{40})\s+"([^"]*)"/.exec(line);
		if (match?.[2] === LOCAL_SIGNING_NAME) return match[1] ?? null;
	}
	return null;
}

type SignOptions = Record<string, unknown>;
type OptionsForFile = (filePath: string) => SignOptions;

/**
 * Local builds are never notarized, so every file is signed without Apple's
 * timestamp server: one dropped request among hundreds of signed files failed
 * the whole build. `@electron/osx-sign` reads the timestamp only from the
 * per-file options electron-builder passes, not from the top-level ones.
 */
export function withoutTimestamp(
	optionsForFile: OptionsForFile | undefined,
): OptionsForFile {
	return (filePath) => ({
		...(optionsForFile?.(filePath) ?? {}),
		timestamp: "none",
	});
}

/**
 * electron-builder's custom `mac.sign`: its options already carry the
 * entitlements for each file. electron-builder looks up only trusted
 * identities, so the local certificate is passed by its SHA-1 instead, with
 * no trust change on this Mac. Without it the build stays ad-hoc.
 */
export async function signWithLocalIdentity(
	options: SignOptions,
): Promise<void> {
	const output = execFileSync(
		"/usr/bin/security",
		["find-identity", "-p", "codesigning"],
		{ encoding: "utf8" },
	);
	const identity = localSigningIdentity(output);
	console.log(
		identity
			? `  • signing with "${LOCAL_SIGNING_NAME}" (${identity})`
			: `  • "${LOCAL_SIGNING_NAME}" not in the keychain: ad-hoc signature`,
	);
	// electron-builder runs from apps/desktop; @electron/osx-sign is its dependency.
	const fromDesktop = createRequire(join(process.cwd(), "package.json"));
	const fromBuilder = createRequire(fromDesktop.resolve("electron-builder"));
	const fromLib = createRequire(fromBuilder.resolve("app-builder-lib"));
	const { signApp } = fromLib("@electron/osx-sign") as {
		signApp: (options: SignOptions) => Promise<void>;
	};
	await signApp({
		...options,
		identity: identity ?? "-",
		identityValidation: false,
		optionsForFile: withoutTimestamp(
			options.optionsForFile as OptionsForFile | undefined,
		),
	});
}
