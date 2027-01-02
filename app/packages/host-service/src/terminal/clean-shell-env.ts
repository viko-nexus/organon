// Types only: host-service no longer runs (phase 13 R6); the Rust host resolves
// the login shell's environment.
export declare function getStrictShellEnvironment(): Promise<
	Record<string, string>
>;
export declare function getToolEnvironment(): Promise<Record<string, string>>;
