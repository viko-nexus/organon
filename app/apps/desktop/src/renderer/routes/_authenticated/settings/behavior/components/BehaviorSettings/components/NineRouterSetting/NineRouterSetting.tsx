import { useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { Label } from "@organon/ui/label";
import { Switch } from "@organon/ui/switch";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { HighlightText } from "renderer/routes/_authenticated/settings/components/HighlightText";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";
import { NINE_ROUTER_DASHBOARD_URL } from "shared/nine-router";

/** 9Router: started with Organon on this Mac; logins are made in its dashboard. */
export function NineRouterSetting() {
	const { t } = useLingui();
	const searchQuery = useSettingsSearchQuery();
	const utils = electronTrpc.useUtils();
	const { data: status } = electronTrpc.nineRouter.status.useQuery(undefined, {
		// 9Router takes a few seconds to start; look again until it answers.
		refetchInterval: (query) => {
			const data = query.state.data;
			return data?.installed && data.settings.autoStart && !data.running
				? 2_000
				: false;
		},
	});
	const setAutoStart = electronTrpc.nineRouter.setAutoStart.useMutation({
		onSettled: () => void utils.nineRouter.status.invalidate(),
	});
	const openUrl = electronTrpc.external.openUrl.useMutation();
	if (!status?.installed) return null;

	const enabled = setAutoStart.isPending
		? setAutoStart.variables.enabled
		: status.settings.autoStart;
	const state = status.running
		? t({ message: "Running on this Mac." })
		: t({ message: "Not running." });

	return (
		<div className="flex items-center justify-between gap-6">
			<div className="min-w-0 flex-1 space-y-0.5">
				<Label htmlFor="nine-router" className="text-sm font-medium">
					<HighlightText
						text={t({ message: "Start 9Router with Organon" })}
						query={searchQuery}
					/>
				</Label>
				<p className="text-xs text-muted-foreground">
					<HighlightText
						text={t({
							message:
								"The 9Router provider runs Claude Code through 9Router, with the accounts you log in to in its dashboard.",
						})}
						query={searchQuery}
					/>{" "}
					{state}
				</p>
			</div>
			<div className="flex shrink-0 items-center gap-3">
				<Button
					size="sm"
					variant="outline"
					disabled={!status.running}
					onClick={() => openUrl.mutate(NINE_ROUTER_DASHBOARD_URL)}
				>
					{t({ message: "Open dashboard" })}
				</Button>
				<Switch
					id="nine-router"
					checked={enabled}
					disabled={setAutoStart.isPending}
					onCheckedChange={(next) => setAutoStart.mutate({ enabled: next })}
				/>
			</div>
		</div>
	);
}
