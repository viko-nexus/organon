import { Trans, useLingui } from "@lingui/react/macro";
import { Label } from "@organon/ui/label";
import { Switch } from "@organon/ui/switch";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { HighlightText } from "renderer/routes/_authenticated/settings/components/HighlightText";

export function ResourceGuardSetting({ searchQuery }: { searchQuery: string }) {
	const { t } = useLingui();
	const utils = electronTrpc.useUtils();
	const { data: state, isLoading } =
		electronTrpc.resourceGuard.state.useQuery();
	const setEnabled = electronTrpc.resourceGuard.setEnabled.useMutation({
		onSuccess: (next) => utils.resourceGuard.state.setData(undefined, next),
	});
	return (
		<div className="flex items-center justify-between">
			<div className="space-y-0.5">
				<Label htmlFor="resource-guard" className="text-sm font-medium">
					<HighlightText
						text={t({ message: "Resource guard" })}
						query={searchQuery}
					/>
				</Label>
				<p className="text-xs text-muted-foreground">
					<Trans>
						When memory runs low, put Messages to sleep, hold automations and
						pause heavy agent processes until memory is free.
					</Trans>
				</p>
			</div>
			<Switch
				id="resource-guard"
				checked={state?.enabled ?? true}
				onCheckedChange={(enabled) => setEnabled.mutate({ enabled })}
				disabled={isLoading || setEnabled.isPending}
			/>
		</div>
	);
}
