import { createFileRoute } from "@tanstack/react-router";
import { ServersView } from "./components/ServersView";

export type ServersSearch = { server?: string };

export const Route = createFileRoute("/_authenticated/_dashboard/servers/")({
	component: ServersPage,
	validateSearch: (search: Record<string, unknown>): ServersSearch => ({
		server: typeof search.server === "string" ? search.server : undefined,
	}),
});

function ServersPage() {
	const { server } = Route.useSearch();
	return <ServersView selected={server ?? null} />;
}
