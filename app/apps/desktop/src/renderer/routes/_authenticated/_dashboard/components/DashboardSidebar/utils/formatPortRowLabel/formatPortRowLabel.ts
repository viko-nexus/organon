import { msg } from "@lingui/core/macro";
import { i18n } from "@organon/i18n";
import type { DashboardSidebarPort } from "../../hooks/useDashboardSidebarPortsData";

/**
 * The address column of a port row: a local port's address, or a remote
 * port marked as remote.
 */
export function formatPortRowLabel({
	port,
}: {
	port: Pick<DashboardSidebarPort, "port" | "hostType">;
}): { text: string; title?: string } {
	if (port.hostType === "local-device") {
		return { text: `localhost:${port.port}` };
	}
	const where = i18n._(msg({ message: "remote", context: "port location" }));
	return { text: `${port.port} · ${where}` };
}
