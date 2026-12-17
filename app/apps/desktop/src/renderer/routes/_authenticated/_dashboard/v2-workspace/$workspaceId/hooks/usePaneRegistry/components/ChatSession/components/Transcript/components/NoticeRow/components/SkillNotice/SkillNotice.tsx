import { Trans, useLingui } from "@lingui/react/macro";
import type { LearnedSkill } from "@organon/chat/protocol";
import { errorMessage } from "@organon/i18n/errors";
import { Button } from "@organon/ui/button";
import { toast } from "@organon/ui/sonner";
import { useMutation } from "@tanstack/react-query";
import { useWorkspaceHostUrl } from "renderer/hooks/host-service/useWorkspaceHostUrl";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { useChatPaneActions } from "../../../../../../providers/ChatPaneActionsProvider";

/** A skill the review of this chat offered to the agent, or saved for it. */
export function SkillNotice({
	itemId,
	skill: told,
}: {
	itemId: string;
	skill: LearnedSkill;
}) {
	const { t } = useLingui();
	const { turnChanges, workspaceId } = useChatPaneActions();
	const hostUrl = useWorkspaceHostUrl(workspaceId ?? null);
	const sessionId = turnChanges?.sessionId;
	const save = useMutation({
		mutationFn: () => {
			if (!hostUrl || !sessionId) throw new Error("Host service unavailable");
			return getHostServiceClientByUrl(hostUrl).skillLearning.save.mutate({
				sessionId,
				itemId,
			});
		},
		onError: (error) =>
			toast.error(t({ message: "Couldn't save the skill" }), {
				description: errorMessage(error),
			}),
	});
	const skill = save.data ?? told;
	const name = (
		<span className="font-medium text-foreground">{skill.slug}</span>
	);

	return (
		<div className="flex items-start justify-between gap-3 rounded-lg border border-border/60 px-3 py-2 text-xs text-muted-foreground">
			<div className="min-w-0 space-y-0.5">
				<p>
					{skill.state === "saved" ? (
						skill.action === "create" ? (
							<Trans>New skill saved: {name}</Trans>
						) : (
							<Trans>Skill updated: {name}</Trans>
						)
					) : skill.action === "create" ? (
						<Trans>Suggested new skill: {name}</Trans>
					) : (
						<Trans>Suggested skill update: {name}</Trans>
					)}
				</p>
				<p className="break-words">{skill.lesson}</p>
			</div>
			{skill.state === "suggested" && hostUrl && sessionId && (
				<Button
					size="xs"
					variant="outline"
					disabled={save.isPending}
					onClick={() => save.mutate()}
				>
					{save.isPending ? <Trans>Saving…</Trans> : <Trans>Save</Trans>}
				</Button>
			)}
		</div>
	);
}
