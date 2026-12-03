import { getHostId } from "@organon/shared/host-info";
import { CLOUD_HOST_ID } from "@organon/shared/host-routing";
import { resolveHostFilter } from "../host-target";

/**
 * The host a workspace command targets: `--local` or `--host`, else this
 * machine. `--host cloud` gives undefined, which callers reject.
 */
export async function resolveWorkspaceHost(flags: {
	host?: string | null;
	local?: boolean | null;
}): Promise<string | undefined> {
	const explicit = resolveHostFilter({
		host: flags.host ?? undefined,
		local: flags.local ?? undefined,
	});
	if (flags.host?.toLowerCase() === CLOUD_HOST_ID) return undefined;
	return explicit ?? getHostId();
}
