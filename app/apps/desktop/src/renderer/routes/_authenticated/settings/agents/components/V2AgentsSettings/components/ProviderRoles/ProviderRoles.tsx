import { Trans, useLingui } from "@lingui/react/macro";
import type { HostAgentConfig } from "@organon/host-service/settings";
import { Button } from "@organon/ui/button";
import { CornerDownRight, UsersRound } from "lucide-react";
import { joinArgs } from "renderer/lib/argv";
import { Section } from "../AgentFormControls";

interface ProviderRolesProps {
	provider: HostAgentConfig;
	/** This provider's role rows. */
	roles: HostAgentConfig[];
	/** Whether an agent can be set to run on this provider. */
	canRunAgents: boolean;
	/** Active agents that do not run on this provider yet. */
	missingActiveAgents: number;
	onRunAll: () => void;
	isRunningAll?: boolean;
	onSelectRole: (role: HostAgentConfig) => void;
}

/** The agents a provider runs; they are added and removed on the agent's page. */
export function ProviderRoles({
	provider,
	roles,
	canRunAgents,
	missingActiveAgents,
	onRunAll,
	isRunningAll = false,
	onSelectRole,
}: ProviderRolesProps) {
	const { t } = useLingui();
	const providerLabel = provider.label;

	return (
		<Section title={t({ message: "Agents" })}>
			<p className="text-sm text-muted-foreground -mt-2">
				{!canRunAgents && roles.length === 0 ? (
					<Trans>
						{providerLabel} cannot run agents yet. Organon runs an agent only on
						a provider that keeps its persona, skills and approval rules.
					</Trans>
				) : roles.length > 0 ? (
					<Trans>
						Agents that run on {providerLabel}, picked from the arrow next to{" "}
						{providerLabel} in the workspace bar. Choose where an agent runs on
						its own page.
					</Trans>
				) : (
					<Trans>
						No agent runs on {providerLabel}. Choose where an agent runs on its
						own page, under Agents.
					</Trans>
				)}
			</p>
			{roles.length > 0 ? (
				<ul className="space-y-1">
					{roles.map((role) => (
						<li key={role.id}>
							<button
								type="button"
								onClick={() => onSelectRole(role)}
								className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent"
							>
								<CornerDownRight className="size-3.5 shrink-0 text-muted-foreground/60" />
								<span className="truncate">{role.label}</span>
								<span className="ml-auto truncate font-mono text-xs text-muted-foreground">
									{joinArgs(role.roleArgs)}
								</span>
							</button>
						</li>
					))}
				</ul>
			) : null}
			{canRunAgents && missingActiveAgents > 0 ? (
				<Button
					variant="outline"
					size="sm"
					onClick={onRunAll}
					disabled={isRunningAll}
					className="gap-1.5"
				>
					<UsersRound className="size-3.5" />
					<Trans>Run all active agents here</Trans>
				</Button>
			) : null}
		</Section>
	);
}
