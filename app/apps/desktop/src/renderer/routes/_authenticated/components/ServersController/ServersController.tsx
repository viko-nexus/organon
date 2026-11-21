import { useNavigate } from "@tanstack/react-router";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { serverHealth } from "renderer/routes/_authenticated/_dashboard/servers/components/ServersView/utils/serverHealth";
import { useServersHealth } from "renderer/routes/_authenticated/_dashboard/stores/serversHealthStore";

/** Takes the background readings into the page and badge, and opens clicked alerts. */
export function ServersController() {
	const navigate = useNavigate();
	const utils = electronTrpc.useUtils();
	electronTrpc.servers.events.useSubscription(undefined, {
		onData: (event) => {
			if (event.type === "reading") {
				utils.servers.read.setData({ alias: event.alias }, event.result);
				useServersHealth
					.getState()
					.set(event.alias, serverHealth(event.result));
				return;
			}
			void navigate({ to: "/servers", search: { server: event.alias } });
		},
	});
	return null;
}
