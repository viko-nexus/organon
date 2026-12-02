import type { TriggerConfigInput } from "@organon/shared/automation-triggers";
import { scheduleProvider } from "./schedule/schedule";
import type { TriggerProvider } from "./types";

export type {
	ProviderOptions,
	TriggerMenuEntry,
	TriggerProvider,
} from "./types";

/**
 * Every provider the editor knows. Organon offers Scheduled only: the event
 * providers needed upstream's cloud credentials and were removed (D-80).
 */
export const TRIGGER_PROVIDERS: TriggerProvider[] = [
	scheduleProvider as TriggerProvider,
];

const byKind = new Map(TRIGGER_PROVIDERS.map((p) => [p.kind, p]));

/**
 * The provider for a config. Throws rather than returning undefined: a config
 * whose kind has no provider is a programming error the editor cannot render
 * around, and a silent blank row would hide it.
 */
export function providerFor(config: TriggerConfigInput): TriggerProvider {
	const provider = byKind.get(config.kind);
	if (!provider) {
		throw new Error(`No trigger provider registered for kind "${config.kind}"`);
	}
	return provider;
}

export function connectorFor(provider: TriggerProvider): string | null {
	return provider.connectionProvider === undefined
		? provider.kind
		: provider.connectionProvider;
}
