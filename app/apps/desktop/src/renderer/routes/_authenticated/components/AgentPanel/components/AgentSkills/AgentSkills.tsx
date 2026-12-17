import { useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { useState } from "react";
import { AgentSkillsDialog } from "./components/AgentSkillsDialog";
import { useAgentSkills } from "./hooks/useAgentSkills";

/** OpenBot's Skills row: how many the agent has on, and the dialog that manages them. */
export function AgentSkills({
	hostUrl,
	agentId,
	agentName,
}: {
	hostUrl: string | null;
	agentId: string;
	agentName: string;
}) {
	const { t } = useLingui();
	const [open, setOpen] = useState(false);
	const { list } = useAgentSkills(hostUrl, agentId);
	const skills = list.data?.skills ?? [];
	const enabled = skills.filter((skill) => skill.enabled).length;
	const total = skills.length;

	return (
		<section className="flex flex-col gap-3">
			<div className="flex items-center justify-between gap-4">
				<h3 className="text-sm font-semibold">{t({ message: "Skills" })}</h3>
				<div className="flex items-center gap-3">
					{total > 0 && (
						<span className="text-xs tabular-nums text-muted-foreground">
							{t({ message: `${enabled} of ${total} on` })}
						</span>
					)}
					<Button
						variant="outline"
						size="sm"
						disabled={!hostUrl}
						onClick={() => {
							// The folder may have changed on disk.
							list.refetch();
							setOpen(true);
						}}
					>
						{t({ message: "Manage" })}
					</Button>
				</div>
			</div>
			<p className="text-xs text-muted-foreground">
				{t({
					message:
						"What this agent looks up when a task matches. Only Claude and 9Router chats use skills for now. A change applies the next time a chat starts.",
				})}
			</p>
			<AgentSkillsDialog
				open={open}
				onOpenChange={setOpen}
				hostUrl={hostUrl}
				agentId={agentId}
				agentName={agentName}
			/>
		</section>
	);
}
