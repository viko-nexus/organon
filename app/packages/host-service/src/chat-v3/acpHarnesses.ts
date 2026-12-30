import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { presetForAcpHarness } from "@organon/chat/core";
import type { HarnessFactory, ResolveAttachment } from "@organon/chat-runtime";
import { createAcpAdapter } from "@organon/chat-runtime";
import { ACP_HARNESSES } from "../chat-agents/acpCatalogue";
import { resolveAgentCli } from "../chat-agents/agentCli";
import { buildChatAgentEnv } from "../chat-agents/agentEnv";
import type { HostDb } from "../db";
import {
	agyMemoryMeta,
	codexMemoryEnv,
	memoryPromptFor,
} from "../memory/inject";
import { claudeInstructionsMeta } from "../terminal-agents/claude-instructions";
import {
	captureSessionAccount,
	usesApiCredentials,
} from "../trpc/router/usage/session-account/session-account";
import { agentBriefing, askingMode, claudeRulesMeta } from "./agentBriefing";
import { storeAgentImage } from "./agentImages";
import { agentLoginCommand } from "./agentLogin";
import type { ChatAgentBridge } from "./chatAgentBridge";

function resolveAdapterEntry(packageName: string): string {
	const moduleRequire = createRequire(import.meta.url);
	const pkgJson = moduleRequire.resolve(`${packageName}/package.json`);
	return join(dirname(pkgJson), "dist/index.js");
}

export function acpHarnessFactory(
	harness: string,
	db: HostDb,
	resolveAttachment: ResolveAttachment,
	agents?: ChatAgentBridge,
): HarnessFactory | null {
	const entry = ACP_HARNESSES[harness];
	if (!entry) return null;

	let adapterEntry: string | undefined;
	if (entry.adapter) {
		try {
			adapterEntry = resolveAdapterEntry(entry.adapter);
		} catch {
			return null;
		}
	}

	return (options) => {
		// The chat's agent and the memory (D-89), read when each chat starts.
		const briefing = () => agentBriefing(db, options.agentProfileId);
		const told = () =>
			[briefing().instructions, memoryPromptFor(db, options.scopeId)]
				.filter(Boolean)
				.join("\n\n");
		return createAcpAdapter({
			command: entry.binary,
			cwd: options.cwd,
			resolveAttachment,
			storeImage: storeAgentImage,
			...((entry.fullAccessModeId ?? entry.startModeId)
				? { defaultModeId: entry.fullAccessModeId ?? entry.startModeId }
				: {}),
			...(entry.clientApprovalModes ? { clientApprovalModes: true } : {}),
			requiredModeId: () => askingMode(options.harness, briefing().rules),
			...(presetForAcpHarness(options.harness) === "claude"
				? {
						sessionMeta: () => ({
							...claudeInstructionsMeta(db, told()),
							...claudeRulesMeta(briefing().rules),
						}),
					}
				: {}),
			...(presetForAcpHarness(options.harness) === "agy"
				? {
						sessionMeta: () => agyMemoryMeta(told()),
					}
				: {}),
			...(entry.forkAtMessage ? { forkAtMessage: true } : {}),
			...(entry.protocolVersion
				? { protocolVersion: entry.protocolVersion }
				: {}),
			onSpawn: (pid) => agents?.spawned(options.sessionId, pid),
			launch: async () => {
				askingMode(options.harness, briefing().rules);
				const cli = await resolveAgentCli({
					binary: entry.binary,
					minVersion: entry.minVersion,
					upgrade: entry.upgrade,
					env: () =>
						buildChatAgentEnv({
							db,
							cwd: options.cwd,
							workspaceId: options.scopeId,
							terminalId: options.terminalId,
							agentConfigId: options.agentConfigId,
							presetId: presetForAcpHarness(options.harness) ?? entry.binary,
						}),
				});
				const env = cli.env;
				void captureSessionAccount(
					entry.binary,
					(entry.binary === "codex" ? env.CODEX_HOME : env.CLAUDE_CONFIG_DIR) ??
						"",
					usesApiCredentials(entry.binary, env),
				)
					.then((account) => {
						if (account) agents?.accountCaptured(options.sessionId, account);
					})
					.catch(() => undefined);
				const loginCommand = agentLoginCommand(entry.binary, env);
				const login = loginCommand ? { loginCommand } : {};
				if (!adapterEntry) {
					return { command: cli.command, args: entry.args, env, ...login };
				}
				if (!entry.executableEnv) {
					throw new Error(
						`${harness} bundles a translator with no way to point it at ${entry.binary}`,
					);
				}
				return {
					command: process.execPath,
					args: [adapterEntry, ...(entry.args ?? [])],
					env: {
						...env,
						...entry.adapterEnv,
						...(entry.binary === "codex" ? codexMemoryEnv(told()) : {}),
						ELECTRON_RUN_AS_NODE: "1",
						[entry.executableEnv]: cli.command,
					},
					...login,
				};
			},
		});
	};
}

export function acpHarnessEntries(
	db: HostDb,
	resolveAttachment: ResolveAttachment,
	agents?: ChatAgentBridge,
): [string, HarnessFactory][] {
	const entries: [string, HarnessFactory][] = [];
	for (const harness of Object.keys(ACP_HARNESSES)) {
		const factory = acpHarnessFactory(harness, db, resolveAttachment, agents);
		if (factory) entries.push([harness, factory]);
	}
	return entries;
}
