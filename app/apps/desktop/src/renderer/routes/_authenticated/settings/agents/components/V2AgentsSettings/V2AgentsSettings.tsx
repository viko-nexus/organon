import { Trans, useLingui } from "@lingui/react/macro";
import type {
	HostAgentConfig,
	HostRolesList,
} from "@organon/host-service/settings";
import { errorMessage } from "@organon/i18n/errors";
import {
	HOST_AGENT_PRESETS,
	type HostAgentPreset,
} from "@organon/shared/host-agent-presets";
import { Skeleton } from "@organon/ui/skeleton";
import { toast } from "@organon/ui/sonner";
import { useLiveQuery } from "@tanstack/react-db";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { Bot } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useIsAgentPresetEnabled } from "renderer/hooks/useIsAgentPresetEnabled";
import {
	V2_AGENT_CONFIGS_QUERY_KEY as QUERY_KEY,
	useV2AgentConfigs,
} from "renderer/hooks/useV2AgentConfigs";
import {
	findLinkedAgent,
	getAgentCommandText,
} from "renderer/lib/agent-launch-command";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { getHostServiceUnavailableMessage } from "renderer/lib/host-service-unavailable";
import { useCollections } from "renderer/routes/_authenticated/providers/CollectionsProvider";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { useScrollReset } from "renderer/routes/_authenticated/settings/hooks/useScrollReset";
import { AgentDetail } from "./components/AgentDetail";
import { AgentRoleDetail } from "./components/AgentRoleDetail";
import {
	AgentsSettingsSidebar,
	agentSelectionId,
} from "./components/AgentsSettingsSidebar";
import {
	type CreateCustomAgentInput,
	NewCustomAgentDetail,
} from "./components/NewCustomAgentDetail";
import { NewRoleDetail } from "./components/NewRoleDetail";
import { ProviderRoles } from "./components/ProviderRoles";
import { linkedPresets, planBarMove } from "./utils/agent-list-groups";

const ROLE_PREFIX = "role:";

const KNOWN_PRESETS: HostAgentPreset[] = HOST_AGENT_PRESETS.map((preset) => ({
	...preset,
	args: [...preset.args],
	promptArgs: [...preset.promptArgs],
	resumeArgs: [...preset.resumeArgs],
	forkArgs: [...preset.forkArgs],
	env: { ...preset.env },
}));

const DESCRIPTION_BY_PRESET_ID = new Map(
	KNOWN_PRESETS.map((preset) => [preset.presetId, preset.description]),
);

/** Auto-creates a linked terminal preset for a newly added agent config
 * (same row shape as the Settings → Terminal "Import agent" flow). */
function insertLinkedTerminalPreset(
	collections: ReturnType<typeof useCollections>,
	agent: HostAgentConfig,
): void {
	if (agent.command.trim().length === 0) return;
	const presets = [...collections.v2TerminalPresets.values()];
	if (presets.some((preset) => preset.agentId === agent.id)) return;
	const maxTabOrder = presets.reduce(
		(max, preset) => Math.max(max, preset.tabOrder),
		-1,
	);
	collections.v2TerminalPresets.insert({
		id: crypto.randomUUID(),
		name: agent.label,
		description: DESCRIPTION_BY_PRESET_ID.get(agent.presetId),
		cwd: "",
		commands: [getAgentCommandText(agent)],
		projectIds: null,
		executionMode: "new-tab",
		tabOrder: maxTabOrder + 1,
		createdAt: new Date(),
		agentId: agent.id,
	});
}

interface V2AgentsSettingsProps {
	/** Config UUID or built-in preset id to select from the current route. */
	initialAgentId?: string | null;
}

export function V2AgentsSettings({
	initialAgentId,
}: V2AgentsSettingsProps = {}) {
	const { t } = useLingui();
	const hostService = useLocalHostService();
	const { activeHostUrl } = hostService;
	const queryClient = useQueryClient();
	const navigate = useNavigate();

	const configsQuery = useV2AgentConfigs(activeHostUrl);
	const isAgentPresetEnabled = useIsAgentPresetEnabled();
	const queryKey = [...QUERY_KEY, activeHostUrl] as const;
	const queryFamily = { queryKey: QUERY_KEY };

	const rolesKey = ["v2-roles", activeHostUrl] as const;
	const rolesQuery = useQuery({
		queryKey: rolesKey,
		queryFn: () => {
			if (!activeHostUrl) throw new Error("No host service");
			return getHostServiceClientByUrl(
				activeHostUrl,
			).settings.roles.list.query();
		},
		enabled: Boolean(activeHostUrl),
	});

	const invalidate = () => {
		void queryClient.invalidateQueries(queryFamily);
		void queryClient.refetchQueries(queryFamily);
		void queryClient.invalidateQueries({ queryKey: ["v2-roles"] });
	};

	const onRolesChanged = (list: HostRolesList) => {
		queryClient.setQueryData(rolesKey, list);
		invalidate();
	};

	const rolesClient = () => {
		if (!activeHostUrl) {
			throw new Error(
				getHostServiceUnavailableMessage(hostService, { action: "addAgent" }),
			);
		}
		return getHostServiceClientByUrl(activeHostUrl).settings.roles;
	};

	const updateCachedConfig = (updated: HostAgentConfig) => {
		queryClient.setQueriesData<HostAgentConfig[]>(queryFamily, (current) =>
			current?.map((config) =>
				config.id === updated.id ? { ...config, ...updated } : config,
			),
		);
	};

	// Linked terminal presets keep a `commands` snapshot as the launch fallback
	// for when the agent config isn't loaded; refresh it so an edited agent
	// command can't resurface stale via that fallback.
	const syncLinkedPresetSnapshots = (updated: HostAgentConfig) => {
		const commandText = getAgentCommandText(updated);
		if (commandText.trim().length === 0) return;
		for (const preset of collections.v2TerminalPresets.values()) {
			if (
				preset.agentId !== updated.id &&
				preset.agentId !== updated.presetId
			) {
				continue;
			}
			if (preset.commands.length === 1 && preset.commands[0] === commandText) {
				continue;
			}
			collections.v2TerminalPresets.update(preset.id, (draft) => {
				draft.commands = [commandText];
			});
		}
	};

	const setupAgentMutation = electronTrpc.settings.setupAgent.useMutation();
	const collections = useCollections();

	// The same rows and `pinnedToBar` flag the workspace presets bar uses, so a
	// switch here and the eye toggle in the bar's menu stay one setting.
	const { data: barPresets = [] } = useLiveQuery(
		(query) => query.from({ v2TerminalPresets: collections.v2TerminalPresets }),
		[collections],
	);

	const handleToggleBar = (config: HostAgentConfig, visible: boolean) => {
		const linked = linkedPresets(config, [
			...collections.v2TerminalPresets.values(),
		]);
		if (linked.length === 0) {
			// No preset yet (e.g. a built-in agent never added to the bar).
			if (visible) insertLinkedTerminalPreset(collections, config);
			return;
		}
		for (const preset of linked) {
			collections.v2TerminalPresets.update(preset.id, (draft) => {
				draft.pinnedToBar = visible;
			});
		}
	};

	const handleMoveInBar = (moved: HostAgentConfig, target: HostAgentConfig) => {
		const updates = planBarMove(moved, target, [
			...collections.v2TerminalPresets.values(),
		]);
		for (const { presetId, tabOrder } of updates) {
			collections.v2TerminalPresets.update(presetId, (draft) => {
				draft.tabOrder = tabOrder;
			});
		}
	};

	const addMutation = useMutation({
		mutationFn: async (preset: HostAgentPreset) => {
			if (!activeHostUrl) {
				throw new Error(
					getHostServiceUnavailableMessage(hostService, {
						action: "addAgent",
					}),
				);
			}
			const { description: _description, ...body } = preset;
			const added =
				await getHostServiceClientByUrl(
					activeHostUrl,
				).settings.agentConfigs.add.mutate(body);
			// Safety net: re-run wrapper/hook setup so Add guarantees the hooks
			// are wired even if boot setup failed or the wrapper was wiped.
			setupAgentMutation.mutate(
				{ agentId: preset.presetId },
				{
					onError: (err) =>
						console.warn(
							`[agents] setupAgent failed for ${preset.presetId}`,
							err,
						),
				},
			);
			return added;
		},
		onSuccess: (added) => {
			setIsCreating(false);
			invalidate();
			if (added?.id) {
				setSelectedAgentId(added.id);
				insertLinkedTerminalPreset(collections, added);
			}
		},
		onError: (err) =>
			toast.error(
				errorMessage(
					err,
					t({
						message: "Failed to add agent",
					}),
				),
			),
	});

	const addCustomMutation = useMutation({
		mutationFn: async (input: CreateCustomAgentInput) => {
			if (!activeHostUrl) {
				throw new Error(
					getHostServiceUnavailableMessage(hostService, {
						action: "addAgent",
					}),
				);
			}
			return getHostServiceClientByUrl(
				activeHostUrl,
			).settings.agentConfigs.add.mutate(input);
		},
		onSuccess: (added) => {
			setIsCreating(false);
			invalidate();
			if (added?.id) {
				setSelectedAgentId(added.id);
				insertLinkedTerminalPreset(collections, added);
			}
		},
		onError: (err) =>
			toast.error(
				errorMessage(
					err,
					t({
						message: "Failed to add agent",
					}),
				),
			),
	});

	const reorderMutation = useMutation({
		mutationFn: (ids: string[]) => {
			if (!activeHostUrl) {
				throw new Error(
					getHostServiceUnavailableMessage(hostService, {
						action: "reorderAgents",
					}),
				);
			}
			return getHostServiceClientByUrl(
				activeHostUrl,
			).settings.agentConfigs.reorder.mutate({ ids });
		},
		onMutate: async (ids) => {
			await queryClient.cancelQueries({
				queryKey: [...QUERY_KEY, activeHostUrl],
			});
			const previous = queryClient.getQueryData<HostAgentConfig[]>(queryKey);
			if (previous) {
				const byId = new Map(previous.map((row) => [row.id, row]));
				const next = ids
					.map((id, index) => {
						const row = byId.get(id);
						return row ? { ...row, order: index } : null;
					})
					.filter((row): row is HostAgentConfig => row !== null);
				queryClient.setQueryData(queryKey, next);
			}
			return { previous };
		},
		onError: (err, _ids, ctx) => {
			if (ctx?.previous) {
				queryClient.setQueryData(queryKey, ctx.previous);
			}
			toast.error(
				errorMessage(
					err,
					t({
						message: "Failed to reorder",
					}),
				),
			);
		},
		onSettled: () => invalidate(),
	});

	const resetMutation = useMutation({
		mutationFn: () => {
			if (!activeHostUrl) {
				throw new Error(
					getHostServiceUnavailableMessage(hostService, {
						action: "resetAgents",
					}),
				);
			}
			return getHostServiceClientByUrl(
				activeHostUrl,
			).settings.agentConfigs.resetToDefaults.mutate();
		},
		onSuccess: () => {
			setIsCreating(false);
			setSelectedAgentId(null);
			void navigate({ to: "/settings/agents" });
			invalidate();
		},
		onError: (err) =>
			toast.error(
				errorMessage(
					err,
					t({
						message: "Failed to reset",
					}),
				),
			),
	});

	const createRoleMutation = useMutation({
		mutationFn: (label: string) => rolesClient().create.mutate({ label }),
		onSuccess: ({ key }) => {
			setIsCreatingRole(false);
			invalidate();
			selectAgent(agentSelectionId(key));
		},
		onError: (err) =>
			toast.error(errorMessage(err, t({ message: "Failed to add agent" }))),
	});

	const runAllAgentsMutation = useMutation({
		mutationFn: (providerId: string) =>
			rolesClient().runAllOnProvider.mutate({ providerId }),
		onSuccess: onRolesChanged,
		onError: (err) =>
			toast.error(
				errorMessage(err, t({ message: "Could not run the agents here" })),
			),
	});

	const toggleRoleMutation = useMutation({
		mutationFn: (input: { key: string; enabled: boolean }) =>
			rolesClient().update.mutate(input),
		onSuccess: onRolesChanged,
		onError: (err) =>
			toast.error(errorMessage(err, t({ message: "Failed to save" }))),
	});

	const configs = configsQuery.data ?? [];
	const roles = rolesQuery.data?.roles ?? [];
	const supportedPresetIds = rolesQuery.data?.supportedPresetIds ?? [];
	const providers = configs.filter((config) => !config.parentId);
	const installedPresetIds = new Set(configs.map((row) => row.presetId));
	const addablePresets = KNOWN_PRESETS.filter(
		(preset) =>
			!installedPresetIds.has(preset.presetId) &&
			isAgentPresetEnabled(preset.presetId),
	);
	const hostServiceUnavailableMessage = getHostServiceUnavailableMessage(
		hostService,
		{ action: "loadAgentSettings" },
	);

	const [selectedAgentId, setSelectedAgentId] = useState<string | null>(null);
	const [isCreating, setIsCreating] = useState(false);
	const [isCreatingRole, setIsCreatingRole] = useState(false);
	const detailRef = useScrollReset<HTMLDivElement>(
		isCreating ? "new" : isCreatingRole ? "new-agent" : selectedAgentId,
	);
	const consumedInitialAgentIdRef = useRef<string | null>(null);

	// Auto-select first agent when none selected, and clear selection when the
	// selected agent disappears. If `initialAgentId` is provided, prefer
	// the matching config whenever the route target changes. Route targets may
	// be either a unique config id or a built-in preset id.
	useEffect(() => {
		if (configs.length === 0) {
			if (selectedAgentId !== null) setSelectedAgentId(null);
			return;
		}
		if (!initialAgentId) {
			consumedInitialAgentIdRef.current = null;
		} else if (consumedInitialAgentIdRef.current !== initialAgentId) {
			if (
				initialAgentId.startsWith(ROLE_PREFIX) &&
				roles.some((role) => agentSelectionId(role.key) === initialAgentId)
			) {
				consumedInitialAgentIdRef.current = initialAgentId;
				setSelectedAgentId(initialAgentId);
				return;
			}
			const match = findLinkedAgent(configs, initialAgentId);
			if (match) {
				consumedInitialAgentIdRef.current = initialAgentId;
				// A role row's page is now its agent's page.
				setSelectedAgentId(
					match.roleKey ? agentSelectionId(match.roleKey) : match.id,
				);
				return;
			}
		}
		const stillExists = selectedAgentId?.startsWith(ROLE_PREFIX)
			? roles.some((role) => agentSelectionId(role.key) === selectedAgentId) ||
				rolesQuery.isLoading
			: providers.some((c) => c.id === selectedAgentId);
		if (!stillExists) setSelectedAgentId(providers[0]?.id ?? null);
	}, [
		configs,
		providers,
		roles,
		rolesQuery.isLoading,
		selectedAgentId,
		initialAgentId,
	]);

	const selectedRole = selectedAgentId?.startsWith(ROLE_PREFIX)
		? (roles.find((role) => agentSelectionId(role.key) === selectedAgentId) ??
			null)
		: null;
	const selectedAgent = selectedRole
		? null
		: (providers.find((c) => c.id === selectedAgentId) ?? null);

	const selectAgent = (id: string) => {
		setSelectedAgentId(id);
		setIsCreating(false);
		setIsCreatingRole(false);
		void navigate({
			to: "/settings/agents/$agentId",
			params: { agentId: id },
		});
	};

	if (configsQuery.isError) {
		return (
			<div className="p-6 text-sm text-destructive">
				<Trans>
					Couldn't load agent settings:{" "}
					{configsQuery.error instanceof Error
						? configsQuery.error.message
						: hostServiceUnavailableMessage}
				</Trans>
			</div>
		);
	}

	return (
		<div className="flex h-full w-full">
			{configsQuery.isLoading ? (
				<SidebarSkeleton />
			) : (
				<AgentsSettingsSidebar
					configs={configs}
					roles={roles}
					onCreateRole={() => {
						setIsCreating(false);
						setIsCreatingRole(true);
					}}
					onToggleRole={(role, enabled) =>
						toggleRoleMutation.mutate({ key: role.key, enabled })
					}
					presets={addablePresets}
					selectedAgentId={selectedAgentId}
					onSelectAgent={selectAgent}
					onAddAgent={(preset) => addMutation.mutate(preset)}
					onCreateCustomAgent={() => {
						setIsCreatingRole(false);
						setIsCreating(true);
					}}
					onReorder={(ids) => reorderMutation.mutate(ids)}
					barPresets={barPresets}
					onToggleBar={handleToggleBar}
					onMoveInBar={handleMoveInBar}
					onResetToDefaults={() => resetMutation.mutate()}
					isAdding={addMutation.isPending}
					isResetting={resetMutation.isPending}
				/>
			)}
			<div ref={detailRef} className="flex-1 overflow-y-auto">
				{isCreating ? (
					<NewCustomAgentDetail
						onCreate={(input) => addCustomMutation.mutate(input)}
						onCancel={() => setIsCreating(false)}
						isSubmitting={addCustomMutation.isPending}
					/>
				) : isCreatingRole ? (
					<NewRoleDetail
						onCreate={(label) => createRoleMutation.mutate(label)}
						onCancel={() => setIsCreatingRole(false)}
						isSubmitting={createRoleMutation.isPending}
					/>
				) : selectedRole ? (
					<AgentRoleDetail
						key={selectedRole.key}
						role={selectedRole}
						providers={providers}
						supportedPresetIds={supportedPresetIds}
						onChanged={onRolesChanged}
						onDeleted={() => {
							invalidate();
							setSelectedAgentId(null);
							void navigate({ to: "/settings/agents" });
						}}
					/>
				) : selectedAgent ? (
					<AgentDetail
						key={selectedAgent.id}
						config={selectedAgent}
						description={
							DESCRIPTION_BY_PRESET_ID.get(selectedAgent.presetId) ??
							t({
								message: "Terminal agent launch configuration",
							})
						}
						onChanged={(updated) => {
							updateCachedConfig(updated);
							syncLinkedPresetSnapshots(updated);
							invalidate();
						}}
						onDeleted={() => {
							setSelectedAgentId(null);
							void navigate({ to: "/settings/agents" });
							invalidate();
						}}
					>
						<ProviderRoles
							key={`roles-${selectedAgent.id}`}
							provider={selectedAgent}
							roles={configs.filter((c) => c.parentId === selectedAgent.id)}
							canRunAgents={supportedPresetIds.includes(selectedAgent.presetId)}
							missingActiveAgents={
								roles.filter(
									(role) =>
										role.enabled &&
										!role.providers.some(
											(p) => p.providerId === selectedAgent.id,
										),
								).length
							}
							onRunAll={() => runAllAgentsMutation.mutate(selectedAgent.id)}
							isRunningAll={runAllAgentsMutation.isPending}
							onSelectRole={(role) => {
								if (role.roleKey) selectAgent(agentSelectionId(role.roleKey));
							}}
						/>
					</AgentDetail>
				) : (
					<EmptyState />
				)}
			</div>
		</div>
	);
}

function SidebarSkeleton() {
	return (
		<div className="w-64 shrink-0 border-r p-3 space-y-3">
			<Skeleton className="h-8 w-full" />
			{[0, 1, 2, 3].map((i) => (
				<Skeleton key={i} className="h-7 w-full" />
			))}
		</div>
	);
}

function EmptyState() {
	return (
		<div className="flex h-full items-center justify-center p-6">
			<div className="text-center">
				<Bot
					aria-hidden="true"
					className="mx-auto size-10 text-muted-foreground/60"
				/>
				<h3 className="mt-3 text-sm font-medium">
					<Trans>No agents yet</Trans>
				</h3>
				<p className="mt-1 text-xs text-muted-foreground">
					<Trans>Add one from the menu in the sidebar to get started.</Trans>
				</p>
			</div>
		</div>
	);
}
