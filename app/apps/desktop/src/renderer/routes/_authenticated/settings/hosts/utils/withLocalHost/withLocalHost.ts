import type { KnownHostRow } from "renderer/hooks/known-hosts/useKnownHosts";

/** The hosts with this device first when the roster lacks it. */
export function withLocalHost(
	hosts: KnownHostRow[],
	local: KnownHostRow | null,
): KnownHostRow[] {
	if (!local || hosts.some((host) => host.machineId === local.machineId))
		return hosts;
	return [local, ...hosts];
}
