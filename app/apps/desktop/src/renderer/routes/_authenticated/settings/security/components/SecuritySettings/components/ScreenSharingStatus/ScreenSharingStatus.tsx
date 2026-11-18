import { Trans } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { cn } from "@organon/ui/utils";
import { LuArrowUpRight } from "react-icons/lu";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { useRemoteAccessStatus } from "../../hooks/useRemoteAccessStatus";

export function ScreenSharingStatus() {
	const { data: status } = useRemoteAccessStatus();
	const openSharing =
		electronTrpc.remoteAccess.openSharingSettings.useMutation();
	if (!status || status.screenSharing === null) return null;

	return (
		<section className="space-y-3">
			<h3 className="font-medium">
				<Trans>Screen Sharing</Trans>
			</h3>
			<div className="flex flex-wrap items-center gap-3 text-sm">
				<span
					aria-hidden="true"
					className={cn(
						"size-2 shrink-0 rounded-full",
						status.screenSharing ? "bg-emerald-500" : "bg-muted-foreground/40",
					)}
				/>
				<span>
					{status.screenSharing ? (
						<Trans>
							On. Another computer on the private network can connect.
						</Trans>
					) : (
						<Trans>
							Off. Turn it on in System Settings › General › Sharing and allow
							only your own account.
						</Trans>
					)}
				</span>
				<Button
					variant="outline"
					size="sm"
					className="h-7 gap-1.5 text-xs"
					onClick={() => openSharing.mutate()}
				>
					<Trans>Open Sharing settings</Trans>
					<LuArrowUpRight className="size-3.5" />
				</Button>
			</div>
		</section>
	);
}
