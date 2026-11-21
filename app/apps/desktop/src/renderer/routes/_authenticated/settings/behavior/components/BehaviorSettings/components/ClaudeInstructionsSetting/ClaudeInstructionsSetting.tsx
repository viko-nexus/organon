import { useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { Label } from "@organon/ui/label";
import { toast } from "@organon/ui/sonner";
import { Textarea } from "@organon/ui/textarea";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { HighlightText } from "renderer/routes/_authenticated/settings/components/HighlightText";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";

/** Text added to every Claude session Organon starts, in a terminal or a chat. */
export function ClaudeInstructionsSetting() {
	const { t } = useLingui();
	const searchQuery = useSettingsSearchQuery();
	const { activeHostUrl } = useLocalHostService();
	const queryClient = useQueryClient();
	const queryKey = ["host-claude-instructions", activeHostUrl] as const;
	const client = activeHostUrl
		? getHostServiceClientByUrl(activeHostUrl)
		: null;

	const saved = useQuery({
		queryKey,
		enabled: !!client,
		queryFn: () => {
			if (!client) throw new Error("Host service unavailable");
			return client.settings.claudeInstructions.get.query();
		},
	});
	const [draft, setDraft] = useState("");
	useEffect(() => {
		if (saved.data) setDraft(saved.data.text);
	}, [saved.data]);

	const onSettled = () => void queryClient.invalidateQueries({ queryKey });
	const onError = () =>
		toast.error(t({ message: "Couldn't save the instructions for Claude" }));
	const save = useMutation({
		mutationFn: (text: string) => {
			if (!client) throw new Error("Host service unavailable");
			return client.settings.claudeInstructions.set.mutate({ text });
		},
		onSuccess: () =>
			toast.success(t({ message: "Saved for new Claude sessions" })),
		onError,
		onSettled,
	});
	const reset = useMutation({
		mutationFn: () => {
			if (!client) throw new Error("Host service unavailable");
			return client.settings.claudeInstructions.reset.mutate();
		},
		onError,
		onSettled,
	});
	const isBusy =
		!client || saved.isLoading || save.isPending || reset.isPending;
	const isChanged =
		saved.data !== undefined && draft.trim() !== saved.data.text;

	return (
		<div className="space-y-2">
			<div className="space-y-0.5">
				<Label htmlFor="claude-instructions" className="text-sm font-medium">
					<HighlightText
						text={t({ message: "Instructions for Claude" })}
						query={searchQuery}
					/>
				</Label>
				<p className="text-xs text-muted-foreground">
					<HighlightText
						text={t({
							message:
								"Added to every Claude session Organon starts, in a terminal or a chat, including 9Router and role agents. Claude outside Organon is not changed. Leave empty for none.",
						})}
						query={searchQuery}
					/>
				</p>
			</div>
			<Textarea
				id="claude-instructions"
				value={draft}
				onChange={(event) => setDraft(event.target.value)}
				disabled={isBusy}
				rows={5}
				className="text-xs"
			/>
			<div className="flex justify-end gap-2">
				<Button
					size="sm"
					variant="ghost"
					disabled={isBusy || saved.data?.isDefault}
					onClick={() => reset.mutate()}
				>
					{t({ message: "Restore default" })}
				</Button>
				<Button
					size="sm"
					disabled={isBusy || !isChanged}
					onClick={() => save.mutate(draft)}
				>
					{t({ message: "Save" })}
				</Button>
			</div>
		</div>
	);
}
