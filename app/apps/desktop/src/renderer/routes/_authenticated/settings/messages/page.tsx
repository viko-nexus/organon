import { createFileRoute } from "@tanstack/react-router";
import { useMemo } from "react";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";
import { getMatchingItemsForSection } from "../utils/settings-search";
import { MessagesSettings } from "./components/MessagesSettings";

export const Route = createFileRoute("/_authenticated/settings/messages/")({
	component: MessagesSettingsPage,
});

function MessagesSettingsPage() {
	const searchQuery = useSettingsSearchQuery();
	const visibleItems = useMemo(() => {
		if (!searchQuery) return null;
		return getMatchingItemsForSection(searchQuery, "messages").map(
			(item) => item.id,
		);
	}, [searchQuery]);
	return <MessagesSettings visibleItems={visibleItems} />;
}
