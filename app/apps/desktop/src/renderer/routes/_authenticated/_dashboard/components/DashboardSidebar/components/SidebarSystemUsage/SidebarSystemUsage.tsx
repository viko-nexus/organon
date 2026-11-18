import { useLingui } from "@lingui/react/macro";
import { useFormat } from "@organon/i18n/react";
import { Tooltip, TooltipContent, TooltipTrigger } from "@organon/ui/tooltip";
import { cn } from "@organon/ui/utils";
import { useNavigate } from "@tanstack/react-router";
import { electronTrpc } from "renderer/lib/electron-trpc";

const REFRESH_MS = 5_000;
const HIGH_USAGE = 0.9;

function Meter({ label, fraction }: { label: string; fraction: number }) {
	const { formatPercent } = useFormat();
	return (
		<div className="min-w-0">
			<div className="flex items-baseline justify-between gap-1 text-[10px] leading-none text-muted-foreground">
				<span className="truncate">{label}</span>
				<span className="tabular-nums text-foreground/80">
					{formatPercent(fraction, { maximumFractionDigits: 0 })}
				</span>
			</div>
			<div className="mt-1 h-1 overflow-hidden rounded-full bg-foreground/10">
				<div
					className={cn(
						"h-full rounded-full transition-[width] duration-500",
						fraction >= HIGH_USAGE ? "bg-amber-500" : "bg-foreground/40",
					)}
					style={{ width: `${Math.round(fraction * 100)}%` }}
				/>
			</div>
		</div>
	);
}

/**
 * CPU, memory and storage of this Mac, refreshed while the window is in front.
 * Shown with the Usage button, under the same "Show usage in sidebar" setting.
 */
export function SidebarSystemUsage() {
	const { t } = useLingui();
	const { formatNumber, formatPercent } = useFormat();
	const navigate = useNavigate();
	const { data: shown } =
		electronTrpc.settings.getShowUsageInSidebar.useQuery();
	const { data } = electronTrpc.resourceMetrics.getSystemUsage.useQuery(
		undefined,
		{
			enabled: shown === true,
			refetchInterval: REFRESH_MS,
			refetchIntervalInBackground: false,
		},
	);
	if (!shown || !data) return null;

	// macOS counts memory in binary and disks in decimal gigabytes; match it.
	const gigabytes = (bytes: number, unit: number) =>
		formatNumber(bytes / unit, {
			style: "unit",
			unit: "gigabyte",
			maximumFractionDigits: 1,
		});
	const cpu = formatPercent(data.cpu, { maximumFractionDigits: 0 });
	const memoryUsed = gigabytes(data.memory.usedBytes, 1024 ** 3);
	const memoryTotal = gigabytes(data.memory.totalBytes, 1024 ** 3);
	const storageUsed = gigabytes(data.storage.usedBytes, 1000 ** 3);
	const storageTotal = gigabytes(data.storage.totalBytes, 1000 ** 3);

	return (
		<Tooltip delayDuration={300}>
			<TooltipTrigger asChild>
				<button
					type="button"
					onClick={() => navigate({ to: "/settings/usage/resources" })}
					aria-label={t({ message: "System usage" })}
					className="mx-2 grid grid-cols-3 gap-3 rounded-md px-2 py-1.5 text-left transition-colors hover:bg-fill-hover"
				>
					<Meter label={t({ message: "CPU" })} fraction={data.cpu} />
					<Meter
						label={t({ message: "RAM" })}
						fraction={data.memory.fraction}
					/>
					<Meter
						label={t({ message: "Disk" })}
						fraction={data.storage.fraction}
					/>
				</button>
			</TooltipTrigger>
			<TooltipContent
				side="top"
				collisionPadding={8}
				className="space-y-0.5 px-2 py-1"
			>
				<p>{t({ message: `CPU: ${cpu} in use` })}</p>
				<p>
					{t({ message: `Memory: ${memoryUsed} of ${memoryTotal} in use` })}
				</p>
				<p>
					{t({ message: `Storage: ${storageUsed} of ${storageTotal} in use` })}
				</p>
			</TooltipContent>
		</Tooltip>
	);
}
