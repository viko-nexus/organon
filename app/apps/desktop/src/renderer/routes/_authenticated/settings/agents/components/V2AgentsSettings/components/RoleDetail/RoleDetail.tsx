import { Trans, useLingui } from "@lingui/react/macro";
import type { HostAgentConfig } from "@organon/host-service/settings";
import { errorMessage } from "@organon/i18n/errors";
import { Button } from "@organon/ui/button";
import { Input } from "@organon/ui/input";
import { toast } from "@organon/ui/sonner";
import { useMutation } from "@tanstack/react-query";
import { Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { getAgentCommandText } from "renderer/lib/agent-launch-command";
import { joinArgs, parseArgs } from "renderer/lib/argv";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { getHostServiceUnavailableMessage } from "renderer/lib/host-service-unavailable";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { AgentDetailHeader, Section, StackedField } from "../AgentFormControls";
import { ClaudeRoleEditor } from "./components/ClaudeRoleEditor";
import { claudeRoleAgentName } from "./utils/claude-role";

interface RoleDetailProps {
	/** The role as the API returns it: launch fields already merged. */
	config: HostAgentConfig;
	provider: HostAgentConfig | null;
	onChanged: (updated: HostAgentConfig) => void;
	onDeleted: () => void;
}

/** A role only names itself and adds args; it launches as its provider. */
export function RoleDetail({
	config,
	provider,
	onChanged,
	onDeleted,
}: RoleDetailProps) {
	const { t } = useLingui();
	const hostService = useLocalHostService();
	const { activeHostUrl } = hostService;
	const [label, setLabel] = useState(config.label);
	const [argsText, setArgsText] = useState(joinArgs(config.roleArgs));

	useEffect(() => {
		setLabel(config.label);
		setArgsText(joinArgs(config.roleArgs));
	}, [config.label, config.roleArgs]);

	const client = () => {
		if (!activeHostUrl) {
			throw new Error(
				getHostServiceUnavailableMessage(hostService, { action: "saveAgent" }),
			);
		}
		return getHostServiceClientByUrl(activeHostUrl).settings.agentConfigs;
	};

	const updateMutation = useMutation({
		mutationFn: (patch: { label?: string; args?: string[] }) =>
			client().update.mutate({ id: config.id, patch }),
		onSuccess: (updated) => onChanged(updated),
		onError: (err) =>
			toast.error(errorMessage(err, t({ message: "Failed to save" }))),
	});

	const removeMutation = useMutation({
		mutationFn: () => client().remove.mutate({ id: config.id }),
		onSuccess: () => onDeleted(),
		onError: (err) =>
			toast.error(errorMessage(err, t({ message: "Failed to remove" }))),
	});

	const handleLabelBlur = () => {
		const next = label.trim();
		if (!next || next === config.label) {
			setLabel(config.label);
			return;
		}
		updateMutation.mutate({ label: next });
	};

	const handleArgsBlur = () => {
		const next = parseArgs(argsText);
		if (joinArgs(next) === joinArgs(config.roleArgs)) return;
		updateMutation.mutate({ args: next });
	};

	const providerLabel = provider?.label ?? config.label;
	const agentName = claudeRoleAgentName(config);

	return (
		<div className="p-6 max-w-3xl w-full mx-auto">
			<AgentDetailHeader
				iconId={config.iconId}
				presetId={config.presetId}
				title={config.label}
				subtitle={t({ message: `Role of ${providerLabel}` })}
			/>
			<div className="space-y-6">
				<Section title={t({ message: "Label" })}>
					<Input
						id={`role-label-${config.id}`}
						value={label}
						onChange={(e) => setLabel(e.target.value)}
						onBlur={handleLabelBlur}
					/>
				</Section>
				<Section title={t({ message: "Launch" })}>
					<StackedField
						label={t({ message: "Role arguments" })}
						hint={t({
							message: `Added after ${providerLabel}'s command. Its resume and fork settings apply.`,
						})}
						htmlFor={`role-args-${config.id}`}
					>
						<Input
							id={`role-args-${config.id}`}
							className="font-mono"
							value={argsText}
							onChange={(e) => setArgsText(e.target.value)}
							onBlur={handleArgsBlur}
						/>
					</StackedField>
					<StackedField label={t({ message: "Runs" })}>
						<p className="font-mono text-xs text-muted-foreground break-all">
							{getAgentCommandText(config)}
						</p>
					</StackedField>
				</Section>
				{agentName ? <ClaudeRoleEditor agentName={agentName} /> : null}
				<div className="flex items-center justify-between gap-8 pt-2">
					<div className="min-w-0 flex-1">
						<div className="text-sm font-medium">
							<Trans>Delete role</Trans>
						</div>
						<p className="text-sm text-muted-foreground mt-0.5">
							<Trans>
								Removes this role from {providerLabel} on this device.
							</Trans>
						</p>
					</div>
					<Button
						variant="destructive"
						size="sm"
						onClick={() => removeMutation.mutate()}
						disabled={removeMutation.isPending}
						className="shrink-0 gap-1.5"
					>
						<Trash2 className="size-3.5" />
						<Trans>Delete</Trans>
					</Button>
				</div>
			</div>
		</div>
	);
}
