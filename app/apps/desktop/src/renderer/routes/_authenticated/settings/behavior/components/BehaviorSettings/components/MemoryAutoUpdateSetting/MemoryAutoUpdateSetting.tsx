import { Trans, useLingui } from "@lingui/react/macro";
import { Label } from "@organon/ui/label";
import { toast } from "@organon/ui/sonner";
import { Switch } from "@organon/ui/switch";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";

export function MemoryAutoUpdateSetting() {
	const { t } = useLingui();
	const { activeHostUrl } = useLocalHostService();
	const queryClient = useQueryClient();
	const queryKey = ["host-memory-auto-update", activeHostUrl] as const;
	const client = activeHostUrl
		? getHostServiceClientByUrl(activeHostUrl)
		: null;
	const preference = useQuery({
		queryKey,
		enabled: !!client,
		queryFn: () => {
			if (!client) throw new Error("Host service unavailable");
			return client.memory.autoUpdate.get.query();
		},
	});
	const save = useMutation({
		mutationFn: (enabled: boolean) => {
			if (!client) throw new Error("Host service unavailable");
			return client.memory.autoUpdate.set.mutate({ enabled });
		},
		onSuccess: (data) => queryClient.setQueryData(queryKey, data),
		onError: () => toast.error(t({ message: "Couldn't change the memory" })),
	});
	return (
		<div className="flex items-center justify-between gap-6">
			<div className="min-w-0 flex-1 space-y-0.5">
				<Label htmlFor="memory-auto-update" className="text-sm font-medium">
					<Trans>Automatically update memory</Trans>
				</Label>
				<p className="text-xs text-muted-foreground">
					<Trans>
						Review chats and save safe memory updates automatically.
					</Trans>
				</p>
				{(!client || preference.isError) && (
					<p className="text-xs text-muted-foreground">
						<Trans>Host unavailable</Trans>
					</p>
				)}
			</div>
			<Switch
				id="memory-auto-update"
				checked={
					save.isPending ? save.variables : (preference.data?.enabled ?? false)
				}
				disabled={!preference.data || save.isPending}
				onCheckedChange={(value) => save.mutate(value)}
			/>
		</div>
	);
}
