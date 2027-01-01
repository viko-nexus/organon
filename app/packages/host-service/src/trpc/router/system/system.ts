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

export const systemRouter = router({
	// Answered by the Rust host (app-rs system_detect.rs), for callers on this machine.
	detectGit: protectedProcedure.query((): GitDetectResult => needsRustHost()),
	detectGhCli: protectedProcedure.query((): GhDetectResult => needsRustHost()),
	detectBrew: protectedProcedure.query((): BrewDetectResult => needsRustHost()),
});
