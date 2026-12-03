import { Trans } from "@lingui/react/macro";
import { createFileRoute } from "@tanstack/react-router";
import { useMemo } from "react";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider/LocalHostServiceProvider";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";
import { z } from "zod";
import { UsageView } from "../usage/components/UsageView";
import {
	getMatchingItemsForSection,
	isItemVisible,
	SETTING_ITEM_ID,
} from "../utils/settings-search";
import { ProviderFallbackSetting } from "./components/ProviderFallbackSetting";

export const Route = createFileRoute("/_authenticated/settings/providers/")({
	validateSearch: z.object({
		accountKey: z.string().optional(),
		agent: z.string().optional(),
	}),
	component: ProvidersPage,
});

function ProvidersPage() {
	const { activeHostUrl } = useLocalHostService();
	const { accountKey, agent } = Route.useSearch();
	const searchQuery = useSettingsSearchQuery();
	const visibleItems = useMemo(() => {
		if (!searchQuery) return null;
		return getMatchingItemsForSection(searchQuery, "providers").map(
			(item) => item.id,
		);
	}, [searchQuery]);

	return (
		<div className="flex flex-col">
			<div className="mx-auto w-full max-w-5xl px-6 pt-6">
				<h2 className="text-xl font-semibold">
					<Trans>Providers</Trans>
				</h2>
				<p className="mt-1 max-w-prose text-sm text-muted-foreground">
					<Trans>
						The accounts each agent provider signs in with, and the provider a
						chat moves to when one runs out.
					</Trans>
				</p>
			</div>
			{isItemVisible(SETTING_ITEM_ID.PROVIDERS_FALLBACK, visibleItems) && (
				<div className="mx-auto w-full max-w-5xl px-6 pt-6">
					<ProviderFallbackSetting hostUrl={activeHostUrl} />
				</div>
			)}
			{isItemVisible(SETTING_ITEM_ID.PROVIDERS_ACCOUNTS, visibleItems) && (
				<UsageView
					hostUrl={activeHostUrl}
					focusedAccountKey={accountKey}
					focusedAgent={agent}
				/>
			)}
		</div>
	);
}
