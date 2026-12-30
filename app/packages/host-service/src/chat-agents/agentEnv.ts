import { execFile } from "node:child_process";
import { delimiter } from "node:path";
import { promisify } from "node:util";
import { getBinDir } from "@organon/agent-setup";
import {
	PROVIDER_KEY_ENV,
	PROVIDER_KEYCHAIN_SERVICE,
	providerKeySecurityBin,
} from "@organon/shared/provider-key";
import { eq } from "drizzle-orm";
import type { HostDb } from "../db";
import { workspaces } from "../db/schema";
import { getProjectIncludingDeleted } from "../projects/local-project-store";
import { buildHostLaunchEnv, waitForTerminalBaseEnv } from "../terminal/env";
import {
	agentLaunchEnv,
	resolveHostAgentConfig,
} from "../terminal-agents/agent-config";
import { chatLaunchPresetId } from "../trpc/router/agents/agents";
import { resolveDefaultAccountTerminalEnv } from "../trpc/router/usage/default-account";

function workspacePaths(
	db: HostDb,
	workspaceId: string,
): { workspacePath: string; rootPath: string } {
	const workspace = db.query.workspaces
		.findFirst({ where: eq(workspaces.id, workspaceId) })
		.sync();
	const project = workspace?.projectId
		? getProjectIncludingDeleted(db, workspace.projectId)
		: undefined;
	return {
		workspacePath: workspace?.worktreePath ?? "",
		rootPath: project?.repoPath ?? "",
	};
}

function withOrganonBinFirst(
	env: Record<string, string>,
): Record<string, string> {
	const binDir = getBinDir();
	const key =
		Object.keys(env).find((name) => name.toUpperCase() === "PATH") ?? "PATH";
	const entries = (env[key] ?? "")
		.split(delimiter)
		.filter((entry) => entry && entry !== binDir);
	return { ...env, [key]: [binDir, ...entries].join(delimiter) };
}

function withoutAmbientKeys(
	env: Record<string, string>,
): Record<string, string> {
	const { ANTHROPIC_API_KEY, ANTHROPIC_AUTH_TOKEN, ...rest } = env;
	return rest;
}

/**
 * The launch env an agent config adds, account dir and keys included. A config
 * edited to run another CLI since the chat started adds nothing: its env
 * belongs to that CLI.
 */
function configEnv(
	db: HostDb,
	agentConfigId: string | undefined,
	presetId: string | undefined,
): Record<string, string> {
	const config = agentConfigId
		? resolveHostAgentConfig(db, agentConfigId)
		: null;
	if (!config || !presetId || chatLaunchPresetId(config) !== presetId)
		return {};
	return agentLaunchEnv(db, config);
}

/**
 * A chat agent is launched with the env a terminal would launch it with, so
 * the same CLI resolves the same tools and auth either way. `~/.organon/bin`
 * leads PATH because a terminal picks that up from the shell bootstrap, which
 * a directly spawned agent never runs, and it is what puts the organon CLI
 * and the agent wrappers in reach. A chat opened with an agent config gets
 * that config's env on top, as its terminal would, so a "Claude (work)" chat
 * runs on the work account; a key set there is the user's own and stays.
 */
export async function buildChatAgentEnv(options: {
	db: HostDb;
	cwd: string;
	workspaceId: string;
	terminalId?: string;
	agentConfigId?: string;
	/** The CLI the chat runs (`claude`, `codex`, …); a config applies only to its own. */
	presetId?: string;
}): Promise<Record<string, string>> {
	await waitForTerminalBaseEnv();
	const paths = workspacePaths(options.db, options.workspaceId);
	const overlay = configEnv(
		options.db,
		options.agentConfigId,
		options.presetId,
	);
	const modelConfig = await gatewayModelConfig(overlay);
	return withOrganonBinFirst({
		...withoutAmbientKeys({
			...buildHostLaunchEnv({
				cwd: options.cwd,
				workspaceId: options.workspaceId,
				terminalId: options.terminalId,
				workspacePath: paths.workspacePath || options.cwd,
				rootPath: paths.rootPath,
			}),
			...resolveDefaultAccountTerminalEnv(options.db),
		}),
		...overlay,
		...(modelConfig ? { CLAUDE_MODEL_CONFIG: modelConfig } : {}),
	});
}

const execFileAsync = promisify(execFile);

/** The claude wrapper's rule: a provider key goes only to https, or to this Mac. */
function sendsKeySafely(base: string): boolean {
	try {
		const url = new URL(base);
		return (
			url.protocol === "https:" ||
			(url.protocol === "http:" &&
				(url.hostname === "localhost" || url.hostname === "127.0.0.1"))
		);
	} catch {
		return false;
	}
}

/** A custom provider's key, as the claude wrapper reads it (D-96). */
async function readKeychainKey(account: string): Promise<string | undefined> {
	try {
		const { stdout } = await execFileAsync(
			providerKeySecurityBin(),
			[
				"find-generic-password",
				"-s",
				PROVIDER_KEYCHAIN_SERVICE,
				"-a",
				account,
				"-w",
			],
			{ timeout: 5_000 },
		);
		return stdout.trim() || undefined;
	} catch {
		return undefined;
	}
}

const GATEWAY_MODELS_TTL_MS = 10 * 60_000;
/** A gateway that did not answer is asked again after this, not on every chat start. */
const GATEWAY_FAILURE_TTL_MS = 30_000;
const gatewayModels = new Map<string, { at: number; config: string | null }>();

/**
 * The models a gateway such as 9Router serves (`GET /v1/models`), as the
 * `CLAUDE_MODEL_CONFIG` allowlist claude-agent-acp reads: a chat on it then
 * offers the gateway's models, ids it does not know shown as they are,
 * instead of Claude's own. `null` keeps Claude's list: no gateway, a config
 * that sets the allowlist itself, or a gateway that does not answer.
 */
export async function gatewayModelConfig(
	env: Record<string, string>,
	fetchModels: typeof fetch = fetch,
	now: () => number = Date.now,
	readProviderKey: (
		account: string,
	) => Promise<string | undefined> = readKeychainKey,
): Promise<string | null> {
	const base = env.ANTHROPIC_BASE_URL?.replace(/\/+$/, "");
	if (!base || env.CLAUDE_MODEL_CONFIG) return null;
	const token = env[PROVIDER_KEY_ENV]
		? sendsKeySafely(base)
			? await readProviderKey(env[PROVIDER_KEY_ENV])
			: undefined
		: env.ANTHROPIC_AUTH_TOKEN || env.ANTHROPIC_API_KEY;
	const key = `${base}\n${token ?? ""}`;
	const cached = gatewayModels.get(key);
	const ttl = cached?.config ? GATEWAY_MODELS_TTL_MS : GATEWAY_FAILURE_TTL_MS;
	if (cached && now() - cached.at < ttl) return cached.config;
	const keep = (config: string | null) => {
		gatewayModels.set(key, { at: now(), config });
		return config;
	};
	try {
		const response = await fetchModels(`${base}/v1/models`, {
			headers: token ? { authorization: `Bearer ${token}` } : {},
			// The token is for this gateway only, never for where it redirects.
			redirect: "error",
			signal: AbortSignal.timeout(3_000),
		});
		if (!response.ok) return keep(null);
		const body = (await response.json()) as { data?: unknown };
		const ids = Array.isArray(body.data)
			? body.data.flatMap((model: { id?: unknown }) =>
					typeof model?.id === "string" && model.id ? [model.id] : [],
				)
			: [];
		if (ids.length === 0) return keep(null);
		return keep(JSON.stringify({ availableModels: ids }));
	} catch {
		return keep(null);
	}
}

/**
 * Where a chat's model, effort and mode picks are remembered. A config with
 * its own env (9Router's address, another account) gets its own memory: its
 * models are not the default account's. Other chats share the harness's.
 */
export function chatSelectionScope(
	db: HostDb,
	harness: string,
	agentConfigId: string | null,
): string {
	const config = agentConfigId
		? resolveHostAgentConfig(db, agentConfigId)
		: null;
	if (!config || Object.keys(config.env).length === 0) return harness;
	return `${harness}@${config.id}`;
}
