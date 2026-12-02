import { msg } from "@lingui/core/macro";
import type { TriggerConfigInput } from "./automation-triggers";
import { i18n } from "./i18n";

/**
 * The integration roster every surface renders from: the web integrations
 * index, the desktop settings pane, and desktop settings search. Icons and
 * accent colors stay per-app; `provider` matches the integration_provider
 * database enum.
 */
export interface Integration {
	provider: string;
	/** Brand name — never translated (see packages/i18n/glossary.md). */
	label: string;
	/**
	 * Display-only, localized at call time: packages/shared is imported by the
	 * CLI and host-service, so these stay functions rather than macro
	 * descriptors and are resolved where they are rendered.
	 */
	description: () => string;
	category: () => string;
	webPath: string;
	/** The trigger kinds a connection to this provider feeds. */
	triggerKinds: readonly TriggerConfigInput["kind"][];
	/**
	 * Powers something besides automations — repositories and pull requests,
	 * the Slack app, tasks. Only these are offered: Organon's automations take
	 * no event triggers, so a connection that only feeds them is not worth a
	 * Connect button.
	 */
	standalone?: boolean;
}

export const INTEGRATIONS = [
	{
		provider: "linear",
		label: "Linear",
		description: () =>
			i18n._(
				msg({
					message: "Sync issues bidirectionally with Linear.",
				}),
			),
		category: () =>
			i18n._(
				msg({
					message: "Task Management",
				}),
			),
		webPath: "/integrations/linear",
		triggerKinds: ["linear"],
		standalone: true,
	},
	{
		provider: "github",
		label: "GitHub",
		description: () =>
			i18n._(
				msg({
					message: "Connect repos and sync pull requests.",
				}),
			),
		category: () =>
			i18n._(
				msg({
					message: "Version Control",
				}),
			),
		webPath: "/integrations/github",
		triggerKinds: ["github"],
		standalone: true,
	},
	{
		provider: "slack",
		label: "Slack",
		description: () =>
			i18n._(
				msg({
					message: "Manage tasks from Slack conversations.",
				}),
			),
		category: () =>
			i18n._(
				msg({
					message: "Communication",
				}),
			),
		webPath: "/integrations/slack",
		triggerKinds: ["slack"],
		standalone: true,
	},
	{
		provider: "notion",
		label: "Notion",
		description: () =>
			i18n._(
				msg({
					message: "Run automations on data source and comment activity.",
				}),
			),
		category: () =>
			i18n._(
				msg({
					message: "Knowledge",
				}),
			),
		webPath: "/integrations/notion",
		triggerKinds: ["notion"],
	},
	{
		provider: "microsoft_teams",
		label: "Microsoft Teams",
		description: () =>
			i18n._(
				msg({
					message: "Trigger automations from Teams channel messages.",
				}),
			),
		category: () =>
			i18n._(
				msg({
					message: "Communication",
				}),
			),
		webPath: "/integrations/microsoft-teams",
		triggerKinds: ["microsoft_teams"],
	},
	{
		provider: "sentry",
		label: "Sentry",
		description: () =>
			i18n._(
				msg({
					message: "Run automations when Sentry issues change.",
				}),
			),
		category: () =>
			i18n._(
				msg({
					message: "Monitoring",
				}),
			),
		webPath: "/integrations/sentry",
		triggerKinds: ["sentry"],
	},
	{
		provider: "google",
		label: "Google",
		description: () =>
			i18n._(
				msg({
					message: "Trigger automations from Gmail.",
				}),
			),
		category: () =>
			i18n._(
				msg({
					message: "Productivity",
				}),
			),
		webPath: "/integrations/google",
		triggerKinds: ["gmail"],
	},
] as const satisfies readonly Integration[];

export type IntegrationProvider = (typeof INTEGRATIONS)[number]["provider"];

/** The integrations to offer: the ones that power something besides automations. */
export function offeredIntegrations() {
	return INTEGRATIONS.filter(
		(integration: Integration) => integration.standalone === true,
	);
}
