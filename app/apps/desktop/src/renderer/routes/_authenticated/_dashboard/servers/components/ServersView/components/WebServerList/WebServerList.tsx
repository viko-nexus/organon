import { Trans } from "@lingui/react/macro";
import { cn } from "@organon/ui/utils";
import type { ServerReading } from "shared/servers";
import { proxyContainers } from "../../utils/proxyContainers";

function serviceDot(state: string): string {
	if (state === "active") return "bg-green-500";
	if (state === "failed") return "bg-red-500";
	if (state === "activating" || state === "reloading") return "bg-amber-500";
	return "bg-muted-foreground/40";
}

function containerDot(state: string, health: string | null): string {
	if (health === "unhealthy") return "bg-red-500";
	if (state === "restarting" || health === "starting") return "bg-amber-500";
	return state === "running" ? "bg-green-500" : "bg-muted-foreground/40";
}

/** nginx, Traefik and the like: systemd units and proxy containers. */
export function WebServerList({ reading }: { reading: ServerReading }) {
	const units = reading.webServices ?? [];
	const proxies =
		reading.containers?.state === "ok"
			? proxyContainers(reading.containers.items)
			: [];
	if (units.length === 0 && proxies.length === 0) return null;
	return (
		<div className="flex flex-col gap-2 rounded-xl border bg-card/40 p-4">
			<h3 className="text-sm font-medium">
				<Trans>Web servers</Trans>
			</h3>
			<div className="flex flex-col divide-y">
				{units.map((unit) => (
					<div
						key={`unit-${unit.name}`}
						className="grid grid-cols-[auto_minmax(0,1fr)_auto_auto] items-center gap-3 py-1.5 text-xs"
					>
						<span
							className={cn("size-2 rounded-full", serviceDot(unit.state))}
						/>
						<span className="truncate font-mono">{unit.name}</span>
						<span className="text-muted-foreground">systemd</span>
						<span
							className={cn(
								"text-right",
								unit.state === "failed"
									? "text-red-600 dark:text-red-400"
									: "text-muted-foreground",
							)}
						>
							{unit.state}
						</span>
					</div>
				))}
				{proxies.map((item) => (
					<div
						key={`container-${item.name}`}
						className="grid grid-cols-[auto_minmax(0,1fr)_auto_auto] items-center gap-3 py-1.5 text-xs"
					>
						<span
							className={cn(
								"size-2 rounded-full",
								containerDot(item.state, item.health),
							)}
						/>
						<span className="truncate font-mono" title={item.image}>
							{item.name}
						</span>
						<span className="text-muted-foreground">Docker</span>
						<span className="text-right text-muted-foreground">
							{item.status}
						</span>
					</div>
				))}
			</div>
		</div>
	);
}
