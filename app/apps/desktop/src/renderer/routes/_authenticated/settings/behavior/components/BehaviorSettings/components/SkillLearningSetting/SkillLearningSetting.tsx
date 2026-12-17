import { Trans, useLingui } from "@lingui/react/macro";
import type { AppRouter } from "@organon/host-service";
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
import type { inferRouterOutputs } from "@trpc/server";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";

type Mode = inferRouterOutputs<AppRouter>["skillLearning"]["get"]["mode"];

export function SkillLearningSetting() {
	const { t } = useLingui();
	const { activeHostUrl } = useLocalHostService();
	const queryClient = useQueryClient();
	const queryKey = ["host-skill-learning", activeHostUrl] as const;
	const client = activeHostUrl
		? getHostServiceClientByUrl(activeHostUrl)
		: null;
	const preference = useQuery({
		queryKey,
		enabled: !!client,
		queryFn: () => {
			if (!client) throw new Error("Host service unavailable");
			return client.skillLearning.get.query();
		},
	});
	const save = useMutation({
		mutationFn: (mode: Mode) => {
			if (!client) throw new Error("Host service unavailable");
			return client.skillLearning.set.mutate({ mode });
		},
		onSuccess: (data) => queryClient.setQueryData(queryKey, data),
		onError: () =>
			toast.error(t({ message: "Couldn't change how agents learn skills" })),
	});

	return (
		<div className="flex items-center justify-between gap-6">
			<div className="min-w-0 flex-1 space-y-0.5">
				<Label htmlFor="skill-learning" className="text-sm font-medium">
					<Trans>Learn skills from chats</Trans>
				</Label>
				<p className="text-xs text-muted-foreground">
					<Trans>
						Review chats with an agent and keep what works as a skill of that
						agent. The review uses the account of the chat.
					</Trans>
				</p>
				{(!client || preference.isError) && (
					<p className="text-xs text-muted-foreground">
						<Trans>Host unavailable</Trans>
					</p>
				)}
			</div>
			<Select
				value={save.isPending ? save.variables : (preference.data?.mode ?? "")}
				onValueChange={(mode) => save.mutate(mode as Mode)}
				disabled={!preference.data || save.isPending}
			>
				<SelectTrigger id="skill-learning" className="w-[180px]">
					<SelectValue />
				</SelectTrigger>
				<SelectContent>
					<SelectItem value="automatic">
						{t({ message: "Automatic" })}
					</SelectItem>
					<SelectItem value="ask">{t({ message: "Ask first" })}</SelectItem>
					<SelectItem value="off">{t({ message: "Off" })}</SelectItem>
				</SelectContent>
			</Select>
		</div>
	);
}
