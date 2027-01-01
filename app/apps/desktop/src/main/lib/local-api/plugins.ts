import {
	removePlugin,
	serializePluginChange,
	setPluginEnabled,
	syncPlugins,
} from "@organon/agent-setup";
import { TRPCError } from "@trpc/server";
import type { LocalProcedure } from "./procedures";

function text(value: unknown, field: string): string {
	if (typeof value !== "string" || !value) {
		throw new TRPCError({
			code: "BAD_REQUEST",
			message: `${field} must be a non-empty string`,
		});
	}
	return value;
}

function marketplaceOf(input: Record<string, unknown>): string | undefined {
	return input.marketplace === undefined
		? undefined
		: text(input.marketplace, "marketplace");
}

/**
 * `organon plugins enable|disable|uninstall|sync` (D-136): the CLI asks the
 * desktop, so agent-setup stays the one writer of installed_plugins.json,
 * ~/.claude.json and the Codex config. Each change waits its turn in the same
 * queue as the desktop's own plugin changes.
 */
export function createPluginProcedures(): Record<string, LocalProcedure> {
	return {
		"plugins.setEnabled": {
			type: "mutation",
			resolve: (raw) => {
				const input = (raw ?? {}) as Record<string, unknown>;
				const name = text(input.name, "name");
				if (typeof input.enabled !== "boolean") {
					throw new TRPCError({
						code: "BAD_REQUEST",
						message: "enabled must be a boolean",
					});
				}
				const enabled = input.enabled;
				const marketplace = marketplaceOf(input);
				return serializePluginChange(async () => {
					const updated = await setPluginEnabled(name, enabled, marketplace);
					return {
						name: updated.name,
						marketplace: updated.marketplace,
						enabled: updated.enabled,
					};
				});
			},
		},
		"plugins.uninstall": {
			type: "mutation",
			resolve: (raw) => {
				const input = (raw ?? {}) as Record<string, unknown>;
				const name = text(input.name, "name");
				const marketplace = marketplaceOf(input);
				return serializePluginChange(async () => {
					const removed = await removePlugin(name, marketplace);
					return {
						name: removed.name,
						marketplace: removed.marketplace,
						version: removed.version,
					};
				});
			},
		},
		"plugins.sync": {
			type: "mutation",
			resolve: () => serializePluginChange(() => syncPlugins()),
		},
	};
}
