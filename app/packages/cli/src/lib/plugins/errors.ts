import { PluginError } from "@organon/agent-setup";
import { CLIError } from "@organon/cli-framework";

function commandHint(error: PluginError): string | undefined {
	if (error.code === "ambiguous") {
		return `Name one with --marketplace <name>, or ${error.plugin}@<marketplace>.`;
	}
	return undefined;
}

export function toCliError(error: unknown): unknown {
	if (!(error instanceof PluginError)) return error;
	const hint = [error.suggestion, commandHint(error)].filter(Boolean).join(" ");
	return new CLIError(error.message, hint || undefined);
}

/** Runs a plugin change, giving its errors the command to run next. */
export async function withPluginHints<T>(work: () => Promise<T>): Promise<T> {
	try {
		return await work();
	} catch (error) {
		throw toCliError(error);
	}
}
