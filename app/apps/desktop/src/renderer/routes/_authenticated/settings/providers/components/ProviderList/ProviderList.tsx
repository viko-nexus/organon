import { Trans, useLingui } from "@lingui/react/macro";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { LuChevronRight, LuSearch } from "react-icons/lu";
import {
	getPresetIcon,
	useIsDarkTheme,
} from "renderer/assets/app-icons/preset-icons";
import { GreekIcon } from "renderer/components/icons/GreekIcon";
import { useHostUsageQuota } from "renderer/hooks/host-service/useHostUsageQuota";
import { useV2AgentConfigs } from "renderer/hooks/useV2AgentConfigs";
import { dedupeUsageAccounts } from "renderer/routes/_authenticated/settings/usage/components/UsageView/utils/dedupeUsageAccounts";
import { isNineRouterConfig } from "renderer/routes/_authenticated/utils/providerEntries";
import { type ProviderRow, providerRows } from "./utils/providerRows";

/** OpenBot's Providers list: Connected, then Other providers, each row opening its page. */
export function ProviderList({ hostUrl }: { hostUrl: string | null }) {
	const { t } = useLingui();
	const isDark = useIsDarkTheme();
	const [query, setQuery] = useState("");
	const { data: accounts } = useHostUsageQuota(hostUrl);
	const { data: configs } = useV2AgentConfigs(hostUrl);
	const { connected, other } = providerRows(
		dedupeUsageAccounts(accounts ?? []),
		(configs ?? []).some(isNineRouterConfig),
		query,
	);

	const summary = (row: ProviderRow) => {
		if (row.id === "9router") {
			return row.accounts > 0
				? t({ message: "Set up as an agent" })
				: t({ message: "Not set up" });
		}
		if (row.accounts === 0) return t({ message: "Not signed in" });
		const count = row.accounts;
		return count === 1
			? t({ message: "1 account" })
			: t({ message: `${count} accounts` });
	};

	const section = (title: string, rows: ProviderRow[]) =>
		rows.length > 0 && (
			<section className="space-y-1.5">
				<h3 className="text-xs font-medium text-muted-foreground">{title}</h3>
				<ul className="divide-y divide-border overflow-hidden rounded-lg border border-border">
					{rows.map((row) => {
						const icon =
							row.id === "9router" ? null : getPresetIcon(row.id, isDark);
						return (
							<li key={row.id}>
								<Link
									to="/settings/providers/$provider"
									params={{ provider: row.id }}
									className="flex items-center gap-3 px-3 py-2.5 text-sm hover:bg-fill-hover"
								>
									{icon ? (
										<img src={icon} alt="" className="size-5" />
									) : (
										<GreekIcon
											name="custom-provider"
											className="size-5 text-muted-foreground"
										/>
									)}
									<span className="min-w-0 flex-1">
										<span className="block font-medium">{row.label}</span>
										<span className="block text-xs text-muted-foreground">
											{summary(row)}
										</span>
									</span>
									<LuChevronRight className="size-4 text-muted-foreground" />
								</Link>
							</li>
						);
					})}
				</ul>
			</section>
		);

	return (
		<div className="space-y-4">
			<div className="relative">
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
			{section(t({ message: "Connected" }), connected)}
			{section(t({ message: "Other providers" }), other)}
			{connected.length === 0 && other.length === 0 && (
				<p className="text-sm text-muted-foreground">
					<Trans>No provider matches.</Trans>
				</p>
			)}
		</div>
	);
}
