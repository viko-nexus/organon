import { Trans, useLingui } from "@lingui/react/macro";
import type { HostAgentConfig } from "@organon/host-service/settings";
import { errorMessage } from "@organon/i18n/errors";
import { Button } from "@organon/ui/button";
import { Input } from "@organon/ui/input";
import { toast } from "@organon/ui/sonner";
import { useMutation } from "@tanstack/react-query";
import { CornerDownRight, Plus } from "lucide-react";
import { useState } from "react";
import { joinArgs, parseArgs } from "renderer/lib/argv";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { getHostServiceUnavailableMessage } from "renderer/lib/host-service-unavailable";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { Section } from "../AgentFormControls";

interface ProviderRolesProps {
	provider: HostAgentConfig;
	roles: HostAgentConfig[];
	onSelectRole: (id: string) => void;
	onAdded: (role: HostAgentConfig) => void;
}

/** The roles of a provider agent, and a form to add one. */
export function ProviderRoles({
	provider,
	roles,
	onSelectRole,
	onAdded,
}: ProviderRolesProps) {
	const { t } = useLingui();
	const hostService = useLocalHostService();
	const { activeHostUrl } = hostService;
	const [label, setLabel] = useState("");
	const [argsText, setArgsText] = useState("");

	const addMutation = useMutation({
		mutationFn: () => {
			if (!activeHostUrl) {
				throw new Error(
					getHostServiceUnavailableMessage(hostService, { action: "addAgent" }),
				);
			}
			return getHostServiceClientByUrl(
				activeHostUrl,
			).settings.agentConfigs.add.mutate({
				parentId: provider.id,
				label: label.trim(),
				command: provider.command,
				args: parseArgs(argsText),
				promptTransport: provider.promptTransport,
				promptArgs: [],
				env: {},
			});
		},
		onSuccess: (role) => {
			setLabel("");
			setArgsText("");
			onAdded(role);
		},
		onError: (err) =>
			toast.error(errorMessage(err, t({ message: "Failed to add role" }))),
	});

	const canAdd = label.trim().length > 0 && !addMutation.isPending;
	const providerLabel = provider.label;

	return (
		<div className="px-6 pb-10 max-w-3xl w-full mx-auto">
			<Section title={t({ message: "Roles" })}>
				<p className="text-sm text-muted-foreground -mt-2">
					<Trans>
						Named variants of {providerLabel}. Each runs {providerLabel}'s
						command with its own extra arguments, and is picked from the arrow
						next to {providerLabel} in the workspace bar.
					</Trans>
				</p>
				{roles.length > 0 ? (
					<ul className="space-y-1">
						{roles.map((role) => (
							<li key={role.id}>
								<button
									type="button"
									onClick={() => onSelectRole(role.id)}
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
				<form
					className="flex items-center gap-2"
					onSubmit={(event) => {
						event.preventDefault();
						if (canAdd) addMutation.mutate();
					}}
				>
					<Input
						aria-label={t({ message: "Role name" })}
						placeholder={t({ message: "Role name" })}
						value={label}
						onChange={(e) => setLabel(e.target.value)}
						className="w-44"
					/>
					<Input
						aria-label={t({ message: "Role arguments" })}
						placeholder={
							provider.presetId === "claude"
								? "--agent tester"
								: t({ message: "Extra arguments" })
						}
						value={argsText}
						onChange={(e) => setArgsText(e.target.value)}
						className="flex-1 font-mono"
					/>
					<Button
						type="submit"
						size="sm"
						disabled={!canAdd}
						className="gap-1.5"
					>
						<Plus className="size-3.5" />
						<Trans>Add role</Trans>
					</Button>
				</form>
			</Section>
		</div>
	);
}
