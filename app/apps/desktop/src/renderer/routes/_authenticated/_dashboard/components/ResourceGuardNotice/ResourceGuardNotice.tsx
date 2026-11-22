import { Trans } from "@lingui/react/macro";
import { formatNumber } from "@organon/i18n/format";
import { Button } from "@organon/ui/button";
import { electronTrpc } from "renderer/lib/electron-trpc";

/** Lists the processes the resource guard paused, with Resume and Stop. */
export function ResourceGuardNotice() {
	const utils = electronTrpc.useUtils();
	const { data } = electronTrpc.resourceGuard.state.useQuery();
	electronTrpc.resourceGuard.events.useSubscription(undefined, {
		onData: (view) => utils.resourceGuard.state.setData(undefined, view),
	});
	const resume = electronTrpc.resourceGuard.resume.useMutation();
	const stop = electronTrpc.resourceGuard.stop.useMutation();
	if (!data || data.paused.length === 0) return null;
	return (
		<output className="fixed right-4 bottom-4 z-50 w-80 rounded-lg border border-border bg-popover p-3 text-sm text-popover-foreground shadow-lg">
			<p className="font-medium">
				<Trans>Paused to keep the Mac usable</Trans>
			</p>
			<p className="mt-0.5 text-xs text-muted-foreground">
				<Trans>Memory is low. These resume when memory is free.</Trans>
			</p>
			<ul className="mt-2 flex flex-col gap-1.5">
				{data.paused.map((process) => {
					const { name } = process;
					const size = formatNumber(process.memoryMb / 1024, {
						maximumFractionDigits: 1,
					});
					return (
						<li key={process.pid} className="flex items-center gap-2">
							<span className="min-w-0 flex-1 truncate font-mono text-xs">
								<Trans>
									{name} · {size} GB
								</Trans>
							</span>
							<Button
								size="sm"
								variant="secondary"
								className="h-6 px-2 text-xs"
								disabled={resume.isPending}
								onClick={() => resume.mutate({ pid: process.pid })}
							>
								<Trans>Resume</Trans>
							</Button>
							<Button
								size="sm"
								variant="ghost"
								className="h-6 px-2 text-xs text-destructive"
								disabled={stop.isPending}
								onClick={() => stop.mutate({ pid: process.pid })}
							>
								<Trans>Stop</Trans>
							</Button>
						</li>
					);
				})}
			</ul>
		</output>
	);
}
