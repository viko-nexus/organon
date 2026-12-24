import { Trans, useLingui } from "@lingui/react/macro";
import type { HostAgentConfig } from "@organon/host-service/settings";
import { errorMessage } from "@organon/i18n/errors";
import { Button } from "@organon/ui/button";
import { toast } from "@organon/ui/sonner";
import { useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { type ReactNode, useState } from "react";
import {
	LuChevronRight,
	LuPencil,
	LuPlus,
	LuSearch,
	LuTrash2,
} from "react-icons/lu";
import {
	getPresetIcon,
	useIsDarkTheme,
} from "renderer/assets/app-icons/preset-icons";
import { GreekIcon } from "renderer/components/icons/GreekIcon";
import { useHostUsageQuota } from "renderer/hooks/host-service/useHostUsageQuota";
import {
	useV2AgentConfigs,
	V2_AGENT_CONFIGS_QUERY_KEY,
} from "renderer/hooks/useV2AgentConfigs";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { dedupeUsageAccounts } from "renderer/routes/_authenticated/_dashboard/usage/components/UsageView/utils/dedupeUsageAccounts";
import { RenameDialog } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/components/RenameDialog";
import { SettingsLinkGroup } from "renderer/routes/_authenticated/settings/components/SettingsLinkGroup";
import {
	SETTINGS_LINK_ROW_CLASS as ROW,
	SettingsLinkRow,
} from "renderer/routes/_authenticated/settings/components/SettingsLinkRow";
import { isNineRouterConfig } from "renderer/routes/_authenticated/utils/providerEntries";
import { AddCustomProviderDialog } from "./components/AddCustomProviderDialog";
import { RemoveCustomProviderDialog } from "./components/RemoveCustomProviderDialog";
import { isCustomProvider, providerAccount } from "./utils/customProviders";
import { type ProviderRow, providerRows } from "./utils/providerRows";

function CustomIcon() {
	return (
		<GreekIcon
			name="custom-provider"
			className="size-5 text-muted-foreground"
		/>
	);
}

function hostOf(url: string | undefined): string {
	try {
		return url ? new URL(url).host : "";
	} catch {
		return url ?? "";
	}
}

/** OpenBot's Providers list: Connected (with search), then Other providers. */
export function ProviderList({ hostUrl }: { hostUrl: string | null }) {
	const { t } = useLingui();
	const isDark = useIsDarkTheme();
	const queryClient = useQueryClient();
	const [query, setQuery] = useState("");
	const [adding, setAdding] = useState(false);
	const [removing, setRemoving] = useState<HostAgentConfig | null>(null);
	const [isRemoving, setIsRemoving] = useState(false);
	const [renaming, setRenaming] = useState<HostAgentConfig | null>(null);
	const { data: accounts } = useHostUsageQuota(hostUrl);
	const { data: configs } = useV2AgentConfigs(hostUrl);
	const { connected, other } = providerRows(
		dedupeUsageAccounts(accounts ?? []),
		query,
	);
	const needle = query.trim().toLowerCase();
	const matches = (label: string) => label.toLowerCase().includes(needle);
	const custom = (configs ?? []).filter(
		(config) => isCustomProvider(config) && matches(config.label),
	);
	const nineRouterSetUp = (configs ?? []).some(isNineRouterConfig);
	const showNineRouter = matches("9Router");

	const summary = (row: ProviderRow) => {
		if (row.email) return row.email;
		if (row.accounts === 0) return t({ message: "Not signed in" });
		const count = row.accounts;
		return count === 1
			? t({ message: "1 account" })
			: t({ message: `${count} accounts` });
	};

	const builtIn = (row: ProviderRow) => {
		const icon = getPresetIcon(row.id, isDark);
		return (
			<li key={row.id}>
				<Link
					to="/settings/providers/$provider"
					params={{ provider: row.id }}
					className={ROW}
				>
					{icon ? <img src={icon} alt="" className="size-5" /> : <CustomIcon />}
					<SettingsLinkRow title={row.label} detail={summary(row)} />
					<LuChevronRight className="size-4 text-muted-foreground" />
				</Link>
			</li>
		);
	};

	const nineRouter = (
		<li key="9router">
			<Link
				to="/settings/providers/$provider"
				params={{ provider: "9router" }}
				className={ROW}
			>
				<CustomIcon />
				<SettingsLinkRow
					title="9Router"
					detail={
						nineRouterSetUp
							? t({ message: "Set up as an agent" })
							: t({ message: "Not set up" })
					}
				/>
				<LuChevronRight className="size-4 text-muted-foreground" />
			</Link>
		</li>
	);

	const customRow = (config: HostAgentConfig) => (
		<li key={config.id} className={ROW}>
			<CustomIcon />
			<SettingsLinkRow
				title={config.label}
				detail={[
					hostOf(config.env.ANTHROPIC_BASE_URL),
					config.env.ANTHROPIC_MODEL,
				]
					.filter(Boolean)
					.join(" · ")}
			/>
			<Button
				variant="ghost"
				size="icon"
				className="size-7"
				aria-label={t({ message: `Rename ${config.label}` })}
				disabled={!hostUrl}
				onClick={() => setRenaming(config)}
			>
				<LuPencil className="size-3.5" />
			</Button>
			<Button
				variant="ghost"
				size="icon"
				className="size-7"
				aria-label={t({ message: `Remove ${config.label}` })}
				onClick={() => setRemoving(config)}
			>
				<LuTrash2 className="size-3.5" />
			</Button>
		</li>
	);

	const connectedRows = [
		...connected.map(builtIn),
		...(showNineRouter && nineRouterSetUp ? [nineRouter] : []),
		...custom.map(customRow),
	];
	const otherRows = [
		...other.map(builtIn),
		...(showNineRouter && !nineRouterSetUp ? [nineRouter] : []),
		<li key="add-custom">
			<button
				type="button"
				className={`${ROW} w-full text-left disabled:opacity-50`}
				disabled={!hostUrl}
				onClick={() => setAdding(true)}
			>
				<LuPlus className="size-5 text-muted-foreground" />
				<SettingsLinkRow
					title={t({ message: "Add custom provider" })}
					detail={t({ message: "An Anthropic-compatible endpoint" })}
				/>
			</button>
		</li>,
	];

	const list = (rows: ReactNode[]) => (
		<ul className="divide-y divide-border overflow-hidden rounded-lg border border-border">
			{rows}
		</ul>
	);

	const remove = async () => {
		if (!removing || !hostUrl) return;
		setIsRemoving(true);
		const client = getHostServiceClientByUrl(hostUrl);
		try {
			// Key first: a provider left without one refuses to launch.
			await client.providers.deleteKey.mutate({
				configId: providerAccount(removing),
			});
			await client.settings.agentConfigs.remove.mutate({ id: removing.id });
			await queryClient.invalidateQueries({
				queryKey: V2_AGENT_CONFIGS_QUERY_KEY,
			});
			setRemoving(null);
		} catch (error) {
			toast.error(errorMessage(error));
		} finally {
			setIsRemoving(false);
		}
	};

	// Only the label changes: the config's env, and so its Keychain item, stay.
	const rename = async (config: HostAgentConfig, name: string) => {
		const label = name.trim();
		if (!label || !hostUrl) return;
		try {
			await getHostServiceClientByUrl(
				hostUrl,
			).settings.agentConfigs.update.mutate({
				id: config.id,
				patch: { label },
			});
			await queryClient.invalidateQueries({
				queryKey: V2_AGENT_CONFIGS_QUERY_KEY,
			});
		} catch (error) {
			toast.error(errorMessage(error));
		}
	};

	return (
		<div className="space-y-5">
			<SettingsLinkGroup
				title={<Trans>Connected</Trans>}
				action={
					<div className="relative w-56">
						<LuSearch className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
						<input
							type="search"
							value={query}
							onChange={(event) => setQuery(event.target.value)}
							placeholder={t({ message: "Search providers" })}
							aria-label={t({ message: "Search providers" })}
							className="h-8 w-full rounded-md border border-border bg-transparent pr-2 pl-8 text-sm outline-none focus:ring-1 focus:ring-ring"
						/>
					</div>
				}
			>
				{connectedRows.length > 0 ? (
					list(connectedRows)
				) : (
					<p className="text-sm text-muted-foreground">
						<Trans>No provider matches.</Trans>
					</p>
				)}
			</SettingsLinkGroup>
			<SettingsLinkGroup title={<Trans>Other providers</Trans>}>
				{list(otherRows)}
			</SettingsLinkGroup>
			{hostUrl && (
				<AddCustomProviderDialog
					hostUrl={hostUrl}
					open={adding}
					onOpenChange={setAdding}
				/>
			)}
			{renaming && (
				<RenameDialog
					name={renaming.label}
					title={t({ message: "Rename provider" })}
					description={t({
						message: "The name shown in the provider list and in chats.",
					})}
					inputLabel={t({ message: "Provider name" })}
					onClose={() => setRenaming(null)}
					onSubmit={(name) => void rename(renaming, name)}
				/>
			)}
			<RemoveCustomProviderDialog
				label={removing?.label ?? null}
				onOpenChange={(open) => {
					if (!open && !isRemoving) setRemoving(null);
				}}
				onConfirm={() => void remove()}
				isRemoving={isRemoving}
			/>
		</div>
	);
}
