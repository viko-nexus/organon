import { CLOUD_HOST_ID } from "@organon/shared/host-routing";

/** The host a new workspace starts on. Organon has no cloud, so a cloud pick falls through. */
export function resolveLaunchHost({
	intentHostId,
	savedHostId,
	machineId,
}: {
	intentHostId: string | null;
	savedHostId: string | null;
	machineId: string | null;
}): string | null {
	const usable = (id: string | null) => (id === CLOUD_HOST_ID ? null : id);
	return usable(intentHostId) ?? usable(savedHostId) ?? machineId;
}
