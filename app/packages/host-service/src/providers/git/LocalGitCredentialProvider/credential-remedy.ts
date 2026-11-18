import type { CredentialProblem } from "../../../runtime/git/types";

/** Where LocalGitCredentialProvider found a token, in lookup order. */
export type TokenSource =
	| "env:GITHUB_TOKEN"
	| "env:GH_TOKEN"
	| "git-credential"
	| "gh-cli";

/** What GitHub rejected, and the one action that replaces it. */
const REJECTED: Record<TokenSource, { credential: string; fix: string }> = {
	"env:GITHUB_TOKEN": {
		credential: "this machine's GITHUB_TOKEN",
		fix: "Update or unset it, then restart Organon.",
	},
	"env:GH_TOKEN": {
		credential: "this machine's GH_TOKEN",
		fix: "Update or unset it, then restart Organon.",
	},
	"git-credential": {
		// `git credential fill` wins over the gh CLI, so `gh auth login` can
		// leave the rejected entry selected.
		credential: "this machine's saved github.com credential",
		fix: "Remove or update that credential, then restart Organon.",
	},
	"gh-cli": {
		// The resolved token is cached for five minutes, so an immediate
		// retry would reuse the rejected one.
		credential: "this machine's gh CLI login",
		fix: "Run `gh auth login`, then restart Organon.",
	},
};

/**
 * Name the credential and the fix in one line. The parenthetical matters:
 * these are the machine's own credentials, and users otherwise reconnect
 * the org's GitHub App integration forever (#6832).
 */
export function localCredentialRemedy(
	problem: CredentialProblem,
	source: TokenSource | null,
): string {
	if (problem === "missing") {
		return "No GitHub login on this machine (the Organon integration doesn't cover this). Run `gh auth login`.";
	}
	const rejected = source && REJECTED[source];
	return rejected
		? `GitHub rejected ${rejected.credential} (not the Organon integration). ${rejected.fix}`
		: "GitHub rejected this machine's GitHub login (not the Organon integration). Run `gh auth login`.";
}
