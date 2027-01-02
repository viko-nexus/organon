// Types only: host-service no longer runs (phase 13 R6). The Rust host builds
// terminal and agent environments; the routers keep their types from here.
import { notServed } from "./not-served.ts";
export const getTerminalBaseEnv: () => Record<string, string> = notServed;
export const waitForTerminalBaseEnv: () => Promise<void> = notServed;
export const buildHostLaunchEnv: (params: {
	cwd: string;
	workspaceId: string;
	workspacePath: string;
	rootPath: string;
	terminalId?: string;
	themeType?: "dark" | "light";
	hostAgentHookUrl?: string;
}) => Record<string, string> = notServed;
