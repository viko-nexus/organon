// The router types package (D-78 A): host-service no longer runs (phase 13 R6), so its root
// gives the types the desktop, the CLI and workspace-client compile against.
export type { HostDb } from "./db";
export type {
	ClientMessage as EventBusClientMessage,
	ServerMessage as EventBusServerMessage,
} from "./events";
export type { ApiAuthProvider } from "./providers/auth";
export type { HostAuthProvider } from "./providers/host-auth";
export type { GitCredentialProvider, GitFactory } from "./runtime/git";
export type {
	SubagentTranscript,
	SubagentTranscriptEntry,
} from "./terminal-agents";
export type {
	DeleteInProgressCause,
	ProjectDirMissingCause,
	TeardownFailureCause,
} from "./trpc/error-types";
export type { AppRouter } from "./trpc/router";
export type { ApiClient, HostServiceContext } from "./types";
