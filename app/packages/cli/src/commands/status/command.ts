import { string } from "@organon/cli-framework";
import { getHostId } from "@organon/shared/host-info";
import { formatDistanceToNowStrict } from "date-fns";
import type { ApiClient } from "../../lib/api-client";
import { command } from "../../lib/command";
import { checkHostHealth } from "../../lib/host/health";
import { isProcessAlive, readManifest } from "../../lib/host/manifest";
import { verifyManifestOwner } from "../../lib/host/manifest-liveness";
import { resolveOrganizationFromContext } from "../../lib/resolve-org";

async function fetchHostName(
	api: ApiClient,
	organizationId: string,
	hostId: string,
): Promise<string | null> {
	try {
		const hosts = await api.host.list.query({ organizationId });
		return hosts.find((row) => row.id === hostId)?.name ?? null;
	} catch {
		return null;
	}
}

export default command({
	description: "Check host service status",
	options: {
		org: string().desc("Organization (id, slug, or name); defaults to active"),
	},
	run: async ({ ctx, options }) => {
		const organization = await resolveOrganizationFromContext(
			ctx.api,
			ctx.config.organizationId,
			options.org,
		);

		const localHostId = getHostId();
		const manifest = readManifest(organization.id);

		if (!manifest) {
			return {
				data: {
					running: false,
					organizationId: organization.id,
					hostId: localHostId,
				},
				message: `Not running for ${organization.name} (hostId ${localHostId})`,
			};
		}

		const alive = isProcessAlive(manifest.pid);
		if (!alive) {
			return {
				data: {
					running: false,
					stale: true,
					pid: manifest.pid,
					organizationId: organization.id,
					hostId: localHostId,
				},
				message: `Stale manifest for ${organization.name} (pid ${manifest.pid} is dead)`,
			};
		}

		// A live pid alone doesn't prove it's ours — OSes recycle pids, and a
		// leftover manifest can point at an unrelated process that happens to
		// share the pid.
		if (!(await verifyManifestOwner(manifest))) {
			return {
				data: {
					running: false,
					stale: true,
					pid: manifest.pid,
					organizationId: organization.id,
					hostId: localHostId,
				},
				message: `Stale manifest for ${organization.name} (pid ${manifest.pid} belongs to a different process)`,
			};
		}

		const [health, hostName] = await Promise.all([
			checkHostHealth(manifest.endpoint, manifest.authToken),
			fetchHostName(ctx.api, organization.id, localHostId),
		]);
		const uptime = formatDistanceToNowStrict(new Date(manifest.startedAt));

		return {
			data: {
				running: true,
				healthy: health.healthy,
				pid: manifest.pid,
				port: Number.parseInt(new URL(manifest.endpoint).port || "0", 10),
				endpoint: manifest.endpoint,
				organizationId: organization.id,
				hostId: localHostId,
				hostName,
				...(health.version ? { hostServiceVersion: health.version } : {}),
				uptimeSec: Math.floor((Date.now() - manifest.startedAt) / 1000),
			},
			message: `${organization.name}: ${hostName ? `${hostName} (${localHostId.slice(0, 8)}…)` : `host ${localHostId.slice(0, 8)}…`} running (pid ${manifest.pid}, up ${uptime})${
				health.healthy ? "" : " — not responding to health check"
			}`,
		};
	},
});
