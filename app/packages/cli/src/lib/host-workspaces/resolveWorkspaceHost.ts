import { getHostId } from "@organon/shared/host-info";
import { resolveHostFilter } from "../host-target";

/** The host a workspace command targets: `--local` or `--host`, else this machine. */
export async function resolveWorkspaceHost(flags: {
	host?: string | null;
	local?: boolean | null;
}): Promise<string> {
	const explicit = resolveHostFilter({
		host: flags.host ?? undefined,
		local: flags.local ?? undefined,
	});
	return explicit ?? getHostId();
}
