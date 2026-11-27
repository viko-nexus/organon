import { Trans, useLingui } from "@lingui/react/macro";
import { Label } from "@organon/ui/label";
import { Switch } from "@organon/ui/switch";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { HighlightText } from "renderer/routes/_authenticated/settings/components/HighlightText";

/** Keep the display, and the computer with it, awake while Organon runs. */
export function KeepScreenOnSetting({ searchQuery }: { searchQuery: string }) {
	const { t } = useLingui();
	const utils = electronTrpc.useUtils();
	const { data: state, isLoading } =
		electronTrpc.settings.getKeepScreenOn.useQuery();
	const setKeepScreenOn = electronTrpc.settings.setKeepScreenOn.useMutation({
		onSuccess: (next) =>
			utils.settings.getKeepScreenOn.setData(undefined, next),
	});
	return (
		<div className="flex items-center justify-between gap-4">
			<div className="space-y-0.5">
				<Label htmlFor="keep-screen-on" className="text-sm font-medium">
					<HighlightText
						text={t({ message: "Keep the screen on" })}
						query={searchQuery}
					/>
				</Label>
				<p className="text-xs text-muted-foreground">
					<Trans>
						The screen and this computer stay awake while Organon is open, on
						battery too. Closing a laptop's lid still puts it to sleep.
					</Trans>
				</p>
			</div>
			<Switch
				id="keep-screen-on"
				checked={state?.enabled ?? false}
				onCheckedChange={(enabled) => setKeepScreenOn.mutate({ enabled })}
				disabled={isLoading || setKeepScreenOn.isPending}
			/>
		</div>
	);
}
