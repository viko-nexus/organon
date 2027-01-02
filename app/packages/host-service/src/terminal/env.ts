// Types only: host-service no longer runs (phase 13 R6). The Rust host builds
// terminal and agent environments; the routers keep their types from here.
export declare function getTerminalBaseEnv(): Record<string, string>;
export declare function waitForTerminalBaseEnv(): Promise<void>;
export declare function buildHostLaunchEnv(params: {
	cwd: string;
	workspaceId: string;
	workspacePath: string;
	rootPath: string;
	terminalId?: string;
	themeType?: "dark" | "light";
	hostAgentHookUrl?: string;
}): Record<string, string>;
