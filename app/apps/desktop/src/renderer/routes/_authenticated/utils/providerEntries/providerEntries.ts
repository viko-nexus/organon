import { isCustomProvider } from "renderer/routes/_authenticated/settings/providers/components/ProviderList/utils/customProviders";
import {
	expandFallbackOrder,
	type FallbackAccount,
	fallbackAccountKey,
	switchableAccounts,
} from "../fallbackOrder";

/** 9Router's plain key in the fallback order; its upstreams are `9router:<provider>`. */
export const NINE_ROUTER_KEY = "9router";

/** A custom provider's entry is `custom:<config id>`; it has no quota and is picked only by hand. */
export const CUSTOM_PROVIDER_KEY = "custom";

export function isCustomProviderKey(key: string): boolean {
	return key.startsWith(`${CUSTOM_PROVIDER_KEY}:`);
}

const PROVIDER_LABELS: Record<string, string> = {
	claude: "Claude",
	codex: "Codex",
	agy: "Antigravity",
};

/** 9Router provider ids whose preset icon has another name. */
const NINE_ROUTER_ICON_IDS: Record<string, string> = {
	antigravity: "agy",
	"gemini-cli": "gemini",
	github: "copilot",
	cursor: "cursor-agent",
};

export function nineRouterIconId(provider: string): string {
	return NINE_ROUTER_ICON_IDS[provider] ?? provider;
}

/** The agent config that runs Claude Code against a 9Router server. */
export function isNineRouterConfig(config: {
	presetId: string;
	label: string;
	env?: Record<string, string>;
}): boolean {
	return (
		config.presetId === "claude" &&
		/9\s*router/i.test(config.label) &&
		!isCustomProvider(config)
	);
}

/** How a chat starts on an entry. */
export interface ProviderLaunch {
	providerEntryKey?: string;
	presetId: string;
	/** The agent config, set for 9Router and a custom provider. */
	configId?: string;
	/** The model name that picks a 9Router upstream, or a custom provider's own model. */
	model?: string;
	/** The login (`fallbackAccountKey`) to make the provider's default first. */
	account?: string;
}

/** One line of the provider list: a provider, one of its logins, or a 9Router upstream. */
export interface ProviderEntry {
	/** Its key in the saved fallback order. */
	key: string;
	label: string;
	/** The preset whose icon it shows. */
	iconId: string;
	/** Null when the provider is not set up on this host. */
	launch: ProviderLaunch | null;
	exhausted: boolean;
}

type QuotaWindows = ReadonlyArray<{ usedPercent: number }>;

const atLimit = (windows: QuotaWindows) =>
	windows.some((window) => window.usedPercent >= 100);

/**
 * Fallback keys out of quota: each login whose last reading is at a limit,
 * whatever its status, and each provider whose every such login and working
 * login is at a limit.
 */
export function exhaustedProviders(
	accounts: ReadonlyArray<
		FallbackAccount & { status: string; windows: QuotaWindows }
	>,
): Set<string> {
	const counted = accounts.filter(
		(account) => account.status === "ok" || atLimit(account.windows),
	);
	return new Set([
		...[...new Set(counted.map((account) => account.agent))].filter((agent) =>
			counted
				.filter((account) => account.agent === agent)
				.every((account) => atLimit(account.windows)),
		),
		...accounts
			.filter((account) => atLimit(account.windows))
			.map(fallbackAccountKey),
	]);
}

/**
 * The saved fallback order as the one provider list (D-88): a provider with
 * more than one login shows as its logins, and 9Router as its upstreams with a
 * quota reading, the same way. No saved key is dropped. Each custom provider
 * follows as an entry of its own.
 */
export function providerEntries({
	order,
	accounts,
	nineRouter = [],
	configs,
	expand = true,
}: {
	order: readonly string[];
	/** False for an agent's own list: its entries are exactly the ones it names. */
	expand?: boolean;
	/** The host's logins with their quota, as `usage.quota` lists them. */
	accounts: ReadonlyArray<
		FallbackAccount & {
			status: string;
			windows: QuotaWindows;
			email?: string | null;
			sourceLabel?: string;
		}
	>;
	/** 9Router's accounts; one upstream provider can have several. */
	nineRouter?: ReadonlyArray<{
		provider: string;
		providerLabel: string;
		windows: QuotaWindows;
	}>;
	configs: ReadonlyArray<{
		id: string;
		presetId: string;
		label: string;
		env?: Record<string, string>;
	}>;
}): ProviderEntry[] {
	const logins = switchableAccounts(accounts);
	const upstreams = nineRouter.filter((account) => account.windows.length > 0);
	const keys = !expand
		? [...new Set(order)]
		: expandFallbackOrder(order, [
				...logins,
				...[...new Set(upstreams.map((account) => account.provider))].map(
					(provider) => ({ agent: NINE_ROUTER_KEY, selection: provider }),
				),
			]);
	const exhausted = exhaustedProviders(accounts);
	const nineRouterConfig = configs.find(isNineRouterConfig);
	const nineRouterLabel = nineRouterConfig?.label ?? "9Router";
	const custom = configs.filter(isCustomProvider);
	const listed = keys.map((key): ProviderEntry => {
		const at = key.indexOf(":");
		const provider = at < 0 ? key : key.slice(0, at);
		const detail = at < 0 ? undefined : key.slice(at + 1);
		if (provider === NINE_ROUTER_KEY) {
			const mine =
				detail === undefined
					? upstreams
					: upstreams.filter((account) => account.provider === detail);
			const model = detail ?? mine[0]?.provider;
			return {
				key,
				label: detail
					? `${nineRouterLabel} · ${mine[0]?.providerLabel ?? detail}`
					: nineRouterLabel,
				iconId: detail ? nineRouterIconId(detail) : "claude",
				// shortcut: the model is the provider id, a family alias on the server (checked 2026-12-04);
				// read the server's model list when an upstream has no alias.
				launch: nineRouterConfig
					? {
							presetId: "claude",
							configId: nineRouterConfig.id,
							...(model ? { model } : {}),
						}
					: null,
				exhausted:
					mine.length > 0 && mine.every((account) => atLimit(account.windows)),
			};
		}
		const config = configs.find(
			(entry) =>
				entry.presetId === provider &&
				entry !== nineRouterConfig &&
				!isCustomProvider(entry),
		);
		const label = config?.label ?? PROVIDER_LABELS[provider] ?? provider;
		const login = logins.find((account) => fallbackAccountKey(account) === key);
		const loginName = login?.email ?? login?.sourceLabel ?? detail;
		const launchLogin =
			login ??
			(detail === undefined
				? logins.find((account) => account.agent === provider)
				: undefined);
		const unavailable =
			detail !== undefined
				? !login
				: (provider === "claude" || provider === "codex") &&
					accounts.some((account) => account.agent === provider) &&
					!logins.some((account) => account.agent === provider);
		return {
			key,
			label: loginName ? `${label} · ${loginName}` : label,
			iconId: provider,
			launch:
				config && !unavailable
					? {
							presetId: provider,
							...(launchLogin
								? { account: fallbackAccountKey(launchLogin) }
								: {}),
						}
					: null,
			exhausted: exhausted.has(key),
		};
	});
	return [
		...listed,
		...custom.map(
			(config): ProviderEntry => ({
				key: `${CUSTOM_PROVIDER_KEY}:${config.id}`,
				label: config.label,
				iconId: "claude",
				launch: {
					presetId: config.presetId,
					configId: config.id,
					...(config.env?.ANTHROPIC_MODEL
						? { model: config.env.ANTHROPIC_MODEL }
						: {}),
				},
				exhausted: false,
			}),
		),
	];
}
