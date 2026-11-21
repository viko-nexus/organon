import { AGENT_CLI_INSTALL_COMMANDS } from "@organon/shared/agent-cli-install";

type AcpTranslator =
	| {
			adapter: string;
			executableEnv: string;
			/** Variables the bundled translator itself reads. */
			adapterEnv?: Record<string, string>;
	  }
	| { adapter?: undefined; executableEnv?: undefined; adapterEnv?: undefined };

export type AcpHarness = {
	registryId: string;
	binary: string;
	args: string[];
	minVersion: string;
	upgrade?: string;
	/** The agent's own id for its unrestricted mode; chats start in it. */
	fullAccessModeId?: string;
	/** For an agent with no unrestricted mode: the mode new chats start in. */
	startModeId?: string;
	clientApprovalModes?: boolean;
	/** Forks a session up to a given message (JetBrains AIR fork point), so a rewind keeps the agent's own history. */
	forkAtMessage?: boolean;
	protocolVersion?: number;
	note: string;
} & AcpTranslator;

export const UNGATED_VERSION = "0.0.0";

export const ACP_HARNESSES: Record<string, AcpHarness> = {
	"claude-acp": {
		registryId: "claude-acp",
		binary: "claude",
		args: [],
		minVersion: "2.1.226",
		adapter: "@agentclientprotocol/claude-agent-acp",
		executableEnv: "CLAUDE_CODE_EXECUTABLE",
		// The adapter serves ACP v2 since 0.95, where steering is not yet
		// supported and turns end differently. Chat is built and tested on v1.
		adapterEnv: { CLAUDE_AGENT_ACP_PROTOCOL: "v1" },
		protocolVersion: 1,
		upgrade: AGENT_CLI_INSTALL_COMMANDS.claude,
		fullAccessModeId: "bypassPermissions",
		forkAtMessage: true,
		note: "2.1.226 verified against adapter 0.85.0: session/new returns the same modes and configOptions as 2.1.286. Adapter 0.107.0 verified with 2.1.226 and 2.1.311: a background subagent ends the turn at its reply, the follow-up arrives as a `turn` async task, and steering is advertised.",
	},
	"codex-acp": {
		registryId: "codex-acp",
		binary: "codex",
		args: [],
		minVersion: "0.160.0",
		adapter: "@agentclientprotocol/codex-acp",
		executableEnv: "CODEX_PATH",
		upgrade: AGENT_CLI_INSTALL_COMMANDS.codex,
		fullAccessModeId: "agent-full-access",
		forkAtMessage: true,
		note: "Conservative: the adapter drives `codex app-server`, and the release that introduced it is not pinned. The native codex adapter's MIN_CODEX_VERSION is 0.143.0, so this floor is probably lowerable once app-server is verified against an older build.",
	},
	"gemini-acp": {
		registryId: "gemini",
		binary: "gemini",
		args: ["--acp"],
		minVersion: "0.62.0",
		upgrade: AGENT_CLI_INSTALL_COMMANDS.gemini,
		note: "Conservative. `--acp` replaced `--experimental-acp`, and the rename release is not pinned beyond being above 0.20.0, which defined only the experimental spelling. Sending `--acp` to a CLI that predates it prints usage and exits 0, which reads as a crash, so the floor errs high.",
	},
	"opencode-acp": {
		registryId: "opencode",
		binary: "opencode",
		args: ["acp"],
		minVersion: "1.15.5",
		upgrade: AGENT_CLI_INSTALL_COMMANDS.opencode,
		note: "1.15.5 verified: initialize reports OpenCode 1.15.5 and session/new returns a session with model options.",
	},
	"pi-acp": {
		registryId: "pi-acp",
		binary: "pi",
		args: [],
		minVersion: UNGATED_VERSION,
		adapter: "pi-acp",
		executableEnv: "PI_ACP_PI_COMMAND",
		note: "Ungated: no pi install was available to verify a floor against, and gating on a guess would reject working versions. It reached the same state before this catalogue, since the harness resolved pi off PATH either way.",
	},
	"pdev-acp": {
		registryId: "pdev-acp",
		binary: "pdev",
		args: ["acp"],
		minVersion: UNGATED_VERSION,
		fullAccessModeId: "bypassPermissions",
		clientApprovalModes: true,
		forkAtMessage: true,
		note: "Ungated: every release, from 0.1.0 on, ships `pdev acp`, so there is no older build to reject and no upgrade command. `pdev acp` is its own ACP server, so no adapter. The desktop bundles it and needs no env: pdev signs in to the router through the organon CLI on PATH.",
	},
	"agy-acp": {
		registryId: "agy-acp",
		binary: "agy",
		args: ["acp"],
		minVersion: "1.5.13",
		upgrade: "agy update",
		startModeId: "accept-edits",
		note: "1.5.13 verified: `agy acp` is its own ACP server (protocol 1), and session/new returns models plus a `mode` config option with default, accept-edits, auto and plan. There is no unrestricted mode, so chats start in accept-edits, as the terminal preset does. The floor is the only build checked; agy updates itself.",
	},
};

/**
 * The floor for a CLI, by the harness that documents it. The non-ACP harnesses
 * drive the same binaries, so they gate on the same versions.
 */
export function cliFloor(harness: string): {
	minVersion: string;
	upgrade?: string;
} {
	const entry = ACP_HARNESSES[harness];
	return {
		minVersion: entry?.minVersion ?? UNGATED_VERSION,
		upgrade: entry?.upgrade,
	};
}

const ACP_HARNESS_BY_PRESET: Record<string, string> = {
	claude: "claude-acp",
	codex: "codex-acp",
	opencode: "opencode-acp",
	pi: "pi-acp",
	pdev: "pdev-acp",
	agy: "agy-acp",
};

export function acpHarnessForPreset(presetId: string): string | undefined {
	return ACP_HARNESS_BY_PRESET[presetId];
}

/** Every preset that runs as a chat, with the CLI its harness launches. */
export function chatPresetBinaries(): { presetId: string; binary: string }[] {
	return Object.entries(ACP_HARNESS_BY_PRESET).flatMap(
		([presetId, harness]) => {
			const binary = ACP_HARNESSES[harness]?.binary;
			return binary ? [{ presetId, binary }] : [];
		},
	);
}
