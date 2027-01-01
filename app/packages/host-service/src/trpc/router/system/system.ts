import type { HostInstallSource } from "@organon/shared/host-version";
import { z } from "zod";
import { protectedProcedure, router } from "../../index";
import { needsRustHost } from "../agent-profiles";

export interface GitDetectResult {
	installed: boolean;
	version: string | null;
	needsCommandLineTools: boolean;
	/** macOS: Apple's "Install Command Line Developer Tools" window is open. */
	installerRunning: boolean;
	error: string | null;
}

export interface GhDetectResult {
	installed: boolean;
	authenticated: boolean;
	version: string | null;
	path: string | null;
}

export interface BrewDetectResult {
	installed: boolean;
	version: string | null;
}

/** The answer of `system.updateStatus`; the Rust host (host_info.rs) says `updatable: false`. */
export interface SelfUpdateStatus {
	phase: "idle" | "downloading" | "restarting" | "failed";
	target: string | null;
	startedAt: number | null;
	error: string | null;
	updatable: boolean;
	installSource: HostInstallSource;
	lastResult: {
		outcome: "updated" | "rolled-back" | "failed";
		from: string;
		to: string;
		at: number;
		error?: string;
	} | null;
}

export const systemRouter = router({
	// Answered by the Rust host (app-rs system_detect.rs), for callers on this machine.
	detectGit: protectedProcedure.query((): GitDetectResult => needsRustHost()),
	detectGhCli: protectedProcedure.query((): GhDetectResult => needsRustHost()),
	detectBrew: protectedProcedure.query((): BrewDetectResult => needsRustHost()),
	updateStatus: protectedProcedure.query(
		(): SelfUpdateStatus => needsRustHost(),
	),
	update: protectedProcedure
		.input(
			z.object({
				version: z
					.string()
					.regex(/^\d+\.\d+\.\d+$/, "Expected a plain semver like 1.27.0")
					.optional(),
				force: z.boolean().optional(),
			}),
		)
		.mutation((): SelfUpdateStatus => needsRustHost()),
});
