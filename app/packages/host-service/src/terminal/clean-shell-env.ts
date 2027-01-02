// Types only: host-service no longer runs (phase 13 R6); the Rust host resolves
// the login shell's environment.
import { notServed } from "./not-served.ts";
export const getStrictShellEnvironment: () => Promise<Record<string, string>> =
	notServed;
export const getToolEnvironment: () => Promise<Record<string, string>> =
	notServed;
