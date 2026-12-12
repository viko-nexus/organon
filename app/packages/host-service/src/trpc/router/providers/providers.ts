import { TRPCError } from "@trpc/server";
import { z } from "zod";
import { queryProcedure, router } from "../../index";

/** A provider's CLI as the login shell finds it (phase 19 step 7). */
export interface ProviderDiagnostics {
	binary: string;
	/** Where the CLI is on PATH; null when it is not installed. */
	path: string | null;
	version: string | null;
	/** The oldest version chat accepts; null when chat does not gate it. */
	minVersion: string | null;
	upgrade: string | null;
	/** Found, and at or past minVersion. */
	supported: boolean;
}

// The Rust host answers this (app-rs providers.rs); this router only declares it for the
// typed client. A call reaches it when the Rust host is off or has no login shell yet.
export const providersRouter = router({
	diagnostics: queryProcedure
		.input(
			z.object({
				provider: z.enum(["claude", "codex", "grok", "agy", "opencode"]),
			}),
		)
		.query((): ProviderDiagnostics => {
			throw new TRPCError({
				code: "NOT_IMPLEMENTED",
				message:
					"Provider diagnostics come from the Rust host, which did not take this call.",
			});
		}),
});
