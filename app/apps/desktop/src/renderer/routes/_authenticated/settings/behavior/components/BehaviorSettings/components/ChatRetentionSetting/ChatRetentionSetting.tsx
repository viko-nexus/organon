import { useLingui } from "@lingui/react/macro";
import { Label } from "@organon/ui/label";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@organon/ui/select";
import { toast } from "@organon/ui/sonner";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { HighlightText } from "renderer/routes/_authenticated/settings/components/HighlightText";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";
import {
	CHAT_RETENTION_CHOICES,
	chatRetentionLabel,
} from "./chatRetentionChoices";

/** How long this Mac keeps a chat with no activity; the host deletes older ones daily. */
export function ChatRetentionSetting() {
	const { t } = useLingui();
	const searchQuery = useSettingsSearchQuery();
	const { activeHostUrl } = useLocalHostService();
	const queryClient = useQueryClient();
	const queryKey = ["host-chat-retention", activeHostUrl] as const;

	const retention = useQuery({
		queryKey,
		enabled: !!activeHostUrl,
		queryFn: () => {
			if (!activeHostUrl) throw new Error("Host service unavailable");
			return getHostServiceClientByUrl(
				activeHostUrl,
			).settings.chatRetention.get.query();
		},
	});
	const save = useMutation({
		mutationFn: (days: number) => {
			if (!activeHostUrl) throw new Error("Host service unavailable");
			return getHostServiceClientByUrl(
				activeHostUrl,
			).settings.chatRetention.set.mutate({ days });
		},
		onSuccess: () => void queryClient.invalidateQueries({ queryKey }),
		onError: () =>
			toast.error(t({ message: "Couldn't update how long chats are kept" })),
	});
	const days = save.isPending ? save.variables : retention.data?.days;

	return (
		<div className="flex items-center justify-between gap-6">
			<div className="min-w-0 flex-1 space-y-0.5">
				<Label htmlFor="chat-retention" className="text-sm font-medium">
					<HighlightText
						text={t({ message: "Keep chat history" })}
						query={searchQuery}
					/>
				</Label>
				<p className="text-xs text-muted-foreground">
					<HighlightText
						text={t({
							message:
								"Chats with no activity for longer than this are deleted from this Mac once a day. Running chats are kept.",
						})}
						query={searchQuery}
					/>
				</p>
			</div>
			<Select
				value={days === undefined ? undefined : String(days)}
				onValueChange={(value) => save.mutate(Number(value))}
				disabled={!activeHostUrl || retention.isLoading || save.isPending}
			>
				<SelectTrigger id="chat-retention" className="w-[180px]">
					<SelectValue />
				</SelectTrigger>
				<SelectContent>
					{CHAT_RETENTION_CHOICES.map((choice) => (
						<SelectItem key={choice} value={String(choice)}>
							{chatRetentionLabel(choice)}
						</SelectItem>
					))}
				</SelectContent>
			</Select>
		</div>
	);
}
