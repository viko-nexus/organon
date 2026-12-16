import { useLingui } from "@lingui/react/macro";
import { errorMessage } from "@organon/i18n/errors";
import {
	Sheet,
	SheetContent,
	SheetDescription,
	SheetHeader,
	SheetTitle,
} from "@organon/ui/sheet";
import { toast } from "@organon/ui/sonner";
import { useState } from "react";
import { AgentPanel } from "renderer/routes/_authenticated/components/AgentPanel";
import { useAgentProfiles } from "renderer/routes/_authenticated/hooks/useAgentProfiles";

/** OpenBot's agent settings beside the chat (D-93): the same panel as Settings › Agents. */
export function AgentSettingsSheet({
	agentId,
	hostUrl,
	open,
	onOpenChange,
}: {
	agentId: string;
	hostUrl: string | null;
	open: boolean;
	onOpenChange: (open: boolean) => void;
}) {
	const { t } = useLingui();
	const { list, update } = useAgentProfiles(hostUrl);
	const agent = list.data?.agents.find((entry) => entry.id === agentId);
	const [reset, setReset] = useState(0);
	return (
		<Sheet open={open} onOpenChange={onOpenChange}>
			<SheetContent
				side="right"
				className="w-[420px] overflow-y-auto sm:max-w-[420px]"
			>
				<SheetHeader>
					<SheetTitle>{t({ message: "Agent settings" })}</SheetTitle>
					<SheetDescription>
						{t({
							message:
								"Changes apply to chats opened for this agent from now on.",
						})}
					</SheetDescription>
				</SheetHeader>
				<div className="px-4 pb-6">
					{agent ? (
						<AgentPanel
							key={agent.id}
							reset={reset}
							agent={agent}
							hostUrl={hostUrl}
							onSaveLong={(patch) =>
								update.mutateAsync({ id: agent.id, ...patch })
							}
							onSave={(patch) =>
								update.mutate(
									{ id: agent.id, ...patch },
									{
										onError: (error) => {
											setReset((n) => n + 1);
											toast.error(errorMessage(error));
										},
									},
								)
							}
						/>
					) : (
						<p className="text-sm text-muted-foreground">
							{list.isPending
								? t({ message: "Loading…" })
								: t({ message: "This agent no longer exists." })}
						</p>
					)}
				</div>
			</SheetContent>
		</Sheet>
	);
}
