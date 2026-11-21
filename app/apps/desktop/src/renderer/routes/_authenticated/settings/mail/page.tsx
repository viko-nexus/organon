import { createFileRoute } from "@tanstack/react-router";
import { useMemo } from "react";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";
import { getMatchingItemsForSection } from "../utils/settings-search";
import { MailSettings } from "./components/MailSettings";

export const Route = createFileRoute("/_authenticated/settings/mail/")({
	component: MailSettingsPage,
});

function MailSettingsPage() {
	const searchQuery = useSettingsSearchQuery();
	const visibleItems = useMemo(() => {
		if (!searchQuery) return null;
		return getMatchingItemsForSection(searchQuery, "mail").map(
			(item) => item.id,
		);
	}, [searchQuery]);
	return <MailSettings visibleItems={visibleItems} />;
}
