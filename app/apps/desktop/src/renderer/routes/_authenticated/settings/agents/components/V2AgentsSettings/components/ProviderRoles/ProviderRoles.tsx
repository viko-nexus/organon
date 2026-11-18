import { Trans, useLingui } from "@lingui/react/macro";
import type { HostAgentConfig } from "@organon/host-service/settings";
import { CornerDownRight } from "lucide-react";
import { joinArgs } from "renderer/lib/argv";
import { Section } from "../AgentFormControls";

interface ProviderRolesProps {
	provider: HostAgentConfig;
	/** This provider's role rows. */
	roles: HostAgentConfig[];
	onSelectRole: (role: HostAgentConfig) => void;
}

/** The agents a provider runs; they are added and removed on the agent's page. */
export function ProviderRoles({
	provider,
	roles,
	onSelectRole,
}: ProviderRolesProps) {
	const { t } = useLingui();
	const providerLabel = provider.label;

	return (
		<div className="px-6 pb-10 max-w-3xl w-full mx-auto">
			<Section title={t({ message: "Agents" })}>
				<p className="text-sm text-muted-foreground -mt-2">
					{roles.length > 0 ? (
						<Trans>
							Agents that run on {providerLabel}, picked from the arrow next to{" "}
							{providerLabel} in the workspace bar. Choose where an agent runs
							on its own page.
						</Trans>
					) : (
						<Trans>
							No agent runs on {providerLabel}. Choose where an agent runs on
							its own page, under Agents.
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
			</Section>
		</div>
	);
}
