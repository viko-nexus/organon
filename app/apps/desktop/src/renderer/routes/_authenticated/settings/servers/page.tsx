import { createFileRoute } from "@tanstack/react-router";
import { useMemo } from "react";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";
import { getMatchingItemsForSection } from "../utils/settings-search";
import { ServersSettings } from "./components/ServersSettings";

export const Route = createFileRoute("/_authenticated/settings/servers/")({
	component: ServersSettingsPage,
});

function ServersSettingsPage() {
	const searchQuery = useSettingsSearchQuery();
	const visibleItems = useMemo(() => {
		if (!searchQuery) return null;
		return getMatchingItemsForSection(searchQuery, "servers").map(
			(item) => item.id,
		);
	}, [searchQuery]);
	return <ServersSettings visibleItems={visibleItems} />;
}
