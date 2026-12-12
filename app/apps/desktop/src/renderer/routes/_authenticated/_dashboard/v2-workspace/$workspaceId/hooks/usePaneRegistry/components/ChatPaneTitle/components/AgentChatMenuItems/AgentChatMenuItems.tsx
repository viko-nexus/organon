import { useLingui } from "@lingui/react/macro";
import {
	DropdownMenuItem,
	DropdownMenuLabel,
	DropdownMenuSeparator,
} from "@organon/ui/dropdown-menu";
import { AgentAvatar } from "renderer/routes/_authenticated/components/AgentAvatar";
import {
	type AgentProfile,
	useAgentProfiles,
} from "renderer/routes/_authenticated/hooks/useAgentProfiles";

/** "Chat with an agent": the agents of Settings › Agents, each opening a new chat for it. */
export function AgentChatMenuItems({
	disabled,
	hostUrl,
	onSelect,
}: {
	/** While the providers are not read yet, an agent's provider cannot be found. */
	disabled: boolean;
	hostUrl: string | null;
	onSelect: (agent: AgentProfile) => void;
}) {
	const { t } = useLingui();
	const agents = useAgentProfiles(hostUrl).list.data?.agents ?? [];
	if (agents.length === 0) return null;
	return (
		<>
			<DropdownMenuSeparator />
			<DropdownMenuLabel className="text-xs font-normal text-muted-foreground">
				{t({ message: "Chat with an agent" })}
			</DropdownMenuLabel>
			{agents.map((agent) => (
				<DropdownMenuItem
					key={agent.id}
					disabled={disabled}
					onSelect={() => onSelect(agent)}
				>
					<AgentAvatar
						id={agent.id}
						name={agent.name}
						className="size-4 text-[10px]"
					/>
					<span className="truncate">{agent.name}</span>
					{agent.title && (
						<span className="ml-auto truncate text-xs text-muted-foreground">
							{agent.title}
						</span>
					)}
				</DropdownMenuItem>
			))}
		</>
	);
}
