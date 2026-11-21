import { Trans, useLingui } from "@lingui/react/macro";
import { Label } from "@organon/ui/label";
import { Switch } from "@organon/ui/switch";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { HighlightText } from "renderer/routes/_authenticated/settings/components/HighlightText";

/** Open Organon when the owner logs in to this Mac (a macOS login item). */
export function OpenAtLoginSetting({ searchQuery }: { searchQuery: string }) {
	const { t } = useLingui();
	const utils = electronTrpc.useUtils();
	const { data: state, isLoading } =
		electronTrpc.settings.getOpenAtLogin.useQuery();
	const setOpenAtLogin = electronTrpc.settings.setOpenAtLogin.useMutation({
		onSuccess: (next) => utils.settings.getOpenAtLogin.setData(undefined, next),
	});
	return (
		<div className="flex items-center justify-between">
			<div className="space-y-0.5">
				<Label htmlFor="open-at-login" className="text-sm font-medium">
					<HighlightText
						text={t({ message: "Open Organon at login" })}
						query={searchQuery}
					/>
				</Label>
				<p className="text-xs text-muted-foreground">
					{state?.needsApproval ? (
						<Trans>
							macOS is waiting for your approval in System Settings › General ›
							Login Items.
						</Trans>
					) : (
						<Trans>Start Organon when you log in, also after a restart.</Trans>
					)}
				</p>
			</div>
			<Switch
				id="open-at-login"
				checked={state?.enabled ?? false}
				onCheckedChange={(enabled) => setOpenAtLogin.mutate({ enabled })}
				disabled={isLoading || setOpenAtLogin.isPending}
			/>
		</div>
	);
}
