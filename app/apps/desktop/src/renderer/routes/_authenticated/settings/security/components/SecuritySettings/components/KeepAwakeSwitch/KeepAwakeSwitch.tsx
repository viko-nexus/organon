import { Trans } from "@lingui/react/macro";
import { Label } from "@organon/ui/label";
import { Switch } from "@organon/ui/switch";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { useRemoteAccessStatus } from "../../hooks/useRemoteAccessStatus";

export function KeepAwakeSwitch() {
	const utils = electronTrpc.useUtils();
	const { data: status } = useRemoteAccessStatus();
	const setKeepAwake = electronTrpc.remoteAccess.setKeepAwake.useMutation({
		onSettled: () => utils.remoteAccess.getStatus.invalidate(),
	});
	const keepAwake = status?.keepAwake;

	return (
		<section className="space-y-2">
			<div className="flex items-center justify-between gap-4">
				<div className="space-y-0.5">
					<Label htmlFor="keep-awake-on-power" className="font-medium">
						<Trans>Keep this Mac awake while plugged in</Trans>
					</Label>
					<p
						id="keep-awake-on-power-description"
						className="text-xs text-muted-foreground"
					>
						<Trans>
							A sleeping Mac cannot be reached. The display can still turn off,
							and on battery the Mac sleeps as usual.
						</Trans>
					</p>
				</div>
				<Switch
					id="keep-awake-on-power"
					aria-describedby="keep-awake-on-power-description"
					checked={keepAwake?.enabled ?? false}
					disabled={!keepAwake || setKeepAwake.isPending}
					onCheckedChange={(enabled) => setKeepAwake.mutate({ enabled })}
				/>
			</div>
			{keepAwake?.enabled && (
				<p className="text-xs text-muted-foreground">
					{keepAwake.active ? (
						<Trans>Holding this Mac awake now.</Trans>
					) : (
						<Trans>
							On battery: this Mac may sleep until it is plugged in.
						</Trans>
					)}
				</p>
			)}
		</section>
	);
}
