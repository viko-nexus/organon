import { Trans } from "@lingui/react/macro";
import { createFileRoute, redirect } from "@tanstack/react-router";
import { useMemo } from "react";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider/LocalHostServiceProvider";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";
import { z } from "zod";
import {
	getMatchingItemsForSection,
	isItemVisible,
	SETTING_ITEM_ID,
} from "../utils/settings-search";
import { DefaultProviderCard } from "./components/DefaultProviderCard";
import { PROVIDER_IDS, ProviderList } from "./components/ProviderList";

export const Route = createFileRoute("/_authenticated/settings/providers/")({
	validateSearch: z.object({
		accountKey: z.string().optional(),
		agent: z.string().optional(),
	}),
	// Links to one account (the quota rings) open that provider's page.
	beforeLoad: ({ search }) => {
		const provider = PROVIDER_IDS.find((id) => id === search.agent);
		if (provider) {
			throw redirect({
				to: "/settings/providers/$provider",
				params: { provider },
				search: { accountKey: search.accountKey },
			});
		}
	},
	component: ProvidersPage,
});

function ProvidersPage() {
	const { activeHostUrl } = useLocalHostService();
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
			</div>
			{isItemVisible(SETTING_ITEM_ID.PROVIDERS_ACCOUNTS, visibleItems) && (
				<div className="mx-auto w-full max-w-5xl space-y-5 px-6 py-6">
					<DefaultProviderCard hostUrl={activeHostUrl} />
					<ProviderList hostUrl={activeHostUrl} />
				</div>
			)}
		</div>
	);
}
