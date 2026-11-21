import { createFileRoute } from "@tanstack/react-router";
import { MessagesView } from "./components/MessagesView";

export type MessagesSearch = { service?: string };

export const Route = createFileRoute("/_authenticated/_dashboard/messages/")({
	component: MessagesPage,
	validateSearch: (search: Record<string, unknown>): MessagesSearch => ({
		service: typeof search.service === "string" ? search.service : undefined,
	}),
});

function MessagesPage() {
	const { service } = Route.useSearch();
	return <MessagesView requestedKey={service ?? null} />;
}
