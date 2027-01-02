import { useLingui } from "@lingui/react/macro";
import { useMemo } from "react";
import {
	type KnownHostRow,
	useKnownHosts,
} from "renderer/hooks/known-hosts/useKnownHosts";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { withLocalHost } from "../../utils/withLocalHost";

/**
 * The hosts the Hosts settings list. The roster came from the cloud, which
 * Organon does not have (local-api answers `host.roster` with []), so this
 * device is added from the local host service.
 */
export function useSettingsHosts(): {
	hosts: KnownHostRow[];
	settled: boolean;
} {
	const { t } = useLingui();
	const { hosts, settled } = useKnownHosts();
	const { machineId, activeOrganizationId, hostServiceStatus } =
		useLocalHostService();
	const localName = t({ message: "This device" });
	const merged = useMemo(
		() =>
			withLocalHost(
				hosts,
				machineId
					? {
							machineId,
							name: localName,
							organizationId: activeOrganizationId ?? "",
							version: null,
							platform: null,
							installSource: null,
							allowCloudWorkspaces: false,
							isOnline: hostServiceStatus === "running",
							isConnecting: hostServiceStatus === "starting",
						}
					: null,
			),
		[hosts, machineId, localName, activeOrganizationId, hostServiceStatus],
	);
	return { hosts: merged, settled };
}
