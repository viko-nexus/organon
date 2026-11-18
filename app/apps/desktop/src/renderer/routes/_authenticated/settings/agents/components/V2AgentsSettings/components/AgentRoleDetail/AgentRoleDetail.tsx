import { Trans, useLingui } from "@lingui/react/macro";
import type {
	HostAgentConfig,
	HostRole,
	HostRolesList,
} from "@organon/host-service/settings";
import { errorMessage } from "@organon/i18n/errors";
import { Button } from "@organon/ui/button";
import { Checkbox } from "@organon/ui/checkbox";
import { Input } from "@organon/ui/input";
import { toast } from "@organon/ui/sonner";
import { Switch } from "@organon/ui/switch";
import { useMutation } from "@tanstack/react-query";
import { Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { AgentIcon } from "renderer/components/AgentIcon";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { getHostServiceUnavailableMessage } from "renderer/lib/host-service-unavailable";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { AgentDetailHeader, Section } from "../AgentFormControls";
import { ClaudeRoleEditor } from "./components/ClaudeRoleEditor";

interface AgentRoleDetailProps {
	role: HostRole;
	/** Provider agents (not roles), in list order. */
	providers: HostAgentConfig[];
	/** Provider preset ids that can run agents. */
	supportedPresetIds: string[];
	onChanged: (list: HostRolesList) => void;
	onDeleted: () => void;
}

/** An agent defined once: where it runs, and its Claude persona, skills and memory. */
export function AgentRoleDetail({
	role,
	providers,
	supportedPresetIds,
	onChanged,
	onDeleted,
}: AgentRoleDetailProps) {
	const { t } = useLingui();
	const hostService = useLocalHostService();
	const { activeHostUrl } = hostService;
	const [label, setLabel] = useState(role.label);

	useEffect(() => {
		setLabel(role.label);
	}, [role.label]);

	const client = () => {
		if (!activeHostUrl) {
			throw new Error(
				getHostServiceUnavailableMessage(hostService, { action: "saveAgent" }),
			);
		}
		return getHostServiceClientByUrl(activeHostUrl).settings.roles;
	};

	const onError = (err: unknown) =>
		toast.error(errorMessage(err, t({ message: "Failed to save" })));

	const updateMutation = useMutation({
		mutationFn: (patch: { label?: string; enabled?: boolean }) =>
			client().update.mutate({ key: role.key, ...patch }),
		onSuccess: onChanged,
		onError,
	});

	const providerMutation = useMutation({
		mutationFn: (input: { providerId: string; enabled: boolean }) =>
			client().setProvider.mutate({ key: role.key, ...input }),
		onSuccess: onChanged,
		onError,
	});

	const removeMutation = useMutation({
		mutationFn: () => client().remove.mutate({ key: role.key }),
		onSuccess: () => onDeleted(),
		onError: (err) =>
			toast.error(errorMessage(err, t({ message: "Failed to remove" }))),
	});

	const handleLabelBlur = () => {
		const next = label.trim();
		if (!next || next === role.label) {
			setLabel(role.label);
			return;
		}
		updateMutation.mutate({ label: next });
	};

	const runsOn = new Set(role.providers.map((entry) => entry.providerId));
	const supportedProviders = providers.filter((provider) =>
		supportedPresetIds.includes(provider.presetId),
	);
	const otherProviderNames = providers
		.filter((provider) => !supportedPresetIds.includes(provider.presetId))
		.map((provider) => provider.label)
		.join(", ");

	return (
		<div className="p-6 max-w-3xl w-full mx-auto">
			<AgentDetailHeader
				presetId="custom"
				title={role.label}
				subtitle={t({
					message: "An agent, run by the providers you pick below",
				})}
			/>
			<div className="space-y-6">
				<Section title={t({ message: "Label" })}>
					<Input
						id={`agent-label-${role.key}`}
						value={label}
						onChange={(e) => setLabel(e.target.value)}
						onBlur={handleLabelBlur}
					/>
				</Section>

				<div className="flex items-center justify-between gap-8">
					<div className="min-w-0 flex-1">
						<div className="text-sm font-medium">
							<Trans>Active</Trans>
						</div>
						<p className="text-sm text-muted-foreground mt-0.5">
							<Trans>
								Listed in the menu of each provider it runs on, in the workspace
								bar.
							</Trans>
						</p>
					</div>
					<Switch
						checked={role.enabled}
						disabled={updateMutation.isPending}
						onCheckedChange={(enabled) => updateMutation.mutate({ enabled })}
						aria-label={t({ message: "Active" })}
					/>
				</div>

				<Section title={t({ message: "Runs on" })}>
					<div className="rounded-md border divide-y">
						{supportedProviders.map((provider) => {
							const id = `agent-${role.key}-on-${provider.id}`;
							return (
								<div
									key={provider.id}
									className="flex items-center gap-2 px-3 py-2"
								>
									<Checkbox
										id={id}
										checked={runsOn.has(provider.id)}
										disabled={providerMutation.isPending}
										onCheckedChange={(value) =>
											providerMutation.mutate({
												providerId: provider.id,
												enabled: value === true,
											})
										}
									/>
									<AgentIcon
										iconId={provider.iconId}
										presetId={provider.presetId}
										className="size-4"
									/>
									<label htmlFor={id} className="flex-1 cursor-pointer text-sm">
										{provider.label}
									</label>
								</div>
							);
						})}
					</div>
					{otherProviderNames ? (
						<p className="text-xs text-muted-foreground">
							{t({ message: `Not supported yet: ${otherProviderNames}` })}
						</p>
					) : null}
				</Section>

				<ClaudeRoleEditor agentName={role.key} />

				<div className="flex items-center justify-between gap-8 pt-2">
					<div className="min-w-0 flex-1">
						<div className="text-sm font-medium">
							<Trans>Delete agent</Trans>
						</div>
						<p className="text-sm text-muted-foreground mt-0.5">
							<Trans>
								Removes it from every provider on this device. Its files in the
								Claude folder stay.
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
