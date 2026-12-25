import type { SessionConfigOption } from "@organon/chat/protocol";
import { TRPCError } from "@trpc/server";
import { z } from "zod";
import { protectedProcedure, queryProcedure, router } from "../../index";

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

/** The options an agent last reported on a configuration (phase 23 step 1). */
export interface LiveOptions {
	configOptions: SessionConfigOption[];
	/** When that chat last changed, in ms. */
	updatedAt: number | null;
}

function needsRustHost(): never {
	throw new TRPCError({
		code: "NOT_IMPLEMENTED",
		message:
			"Provider keys are kept by the Rust host, which did not take this call.",
	});
}

// Mirrors app-rs provider_keys.rs: a config id, and the characters API keys use.
const configId = z.string().regex(/^[A-Za-z0-9][A-Za-z0-9-]{0,63}$/);
const apiKey = z
	.string()
	.regex(/^[A-Za-z0-9._~+/=:][A-Za-z0-9._~+/=:-]{0,1023}$/, {
		message: "The key has characters API keys do not use.",
	});

// The Rust host answers these (app-rs providers.rs); this router only declares it for the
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
	// The Rust host reads them from chat.db (app-rs chat_db.rs `last_live_options`). Here they
	// are unknown, so the picker keeps to the catalog.
	liveOptions: queryProcedure
		.input(
			z.object({
				agentConfigId: z.string().min(1),
				account: z.string().optional(),
			}),
		)
		.query((): LiveOptions | null => null),
	saveKey: protectedProcedure
		.input(z.object({ configId, key: apiKey }))
		.mutation((): { ok: true } => needsRustHost()),
	deleteKey: protectedProcedure
		.input(z.object({ configId }))
		.mutation((): { ok: true } => needsRustHost()),
});
