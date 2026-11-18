import {
	closestCenter,
	DndContext,
	type DragEndEvent,
	KeyboardSensor,
	MouseSensor,
	TouchSensor,
	useSensor,
	useSensors,
} from "@dnd-kit/core";
import {
	arrayMove,
	SortableContext,
	useSortable,
	verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { Trans, useLingui } from "@lingui/react/macro";
import type { HostAgentConfig, HostRole } from "@organon/host-service/settings";
import type { HostAgentPreset } from "@organon/shared/host-agent-presets";
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuItem,
	DropdownMenuSeparator,
	DropdownMenuTrigger,
} from "@organon/ui/dropdown-menu";
import { Switch } from "@organon/ui/switch";
import { cn } from "@organon/ui/utils";
import { Bot, Plus, Wrench } from "lucide-react";
import { useMemo } from "react";
import { LuGripVertical } from "react-icons/lu";
import { AgentIcon } from "renderer/components/AgentIcon";
import {
	SettingsListSidebar,
	settingsListItemClass,
} from "../../../../../components/SettingsListSidebar";
import {
	type AgentListRow,
	type BarPresetLike,
	buildAgentListRows,
	mergeSubsetOrder,
	sameDragBucket,
} from "../../utils/agent-list-groups";

type ProviderRow = AgentListRow<HostAgentConfig>;
type SidebarRow = ProviderRow | { kind: "agent"; role: HostRole };

/** Selection id of an agent in the list; providers use their config id. */
export function agentSelectionId(key: string): string {
	return `role:${key}`;
}

interface AgentsSettingsSidebarProps {
	configs: HostAgentConfig[];
	/** Agents defined once and run on providers (Developer, Tester, …). */
	roles: HostRole[];
	presets: HostAgentPreset[];
	selectedAgentId: string | null;
	onSelectAgent: (id: string) => void;
	onCreateRole: () => void;
	onToggleRole: (role: HostRole, enabled: boolean) => void;
	onAddAgent: (preset: HostAgentPreset) => void;
	onCreateCustomAgent: () => void;
	onReorder: (orderedIds: string[]) => void;
	/** Terminal presets, for which providers the workspace bar shows. */
	barPresets: readonly BarPresetLike[];
	onToggleBar: (config: HostAgentConfig, visible: boolean) => void;
	/** A provider shown in the bar was dragged onto another shown provider. */
	onMoveInBar: (moved: HostAgentConfig, target: HostAgentConfig) => void;
	onResetToDefaults: () => void;
	isAdding: boolean;
	isResetting: boolean;
}

export function AgentsSettingsSidebar({
	configs,
	roles,
	presets,
	selectedAgentId,
	onSelectAgent,
	onCreateRole,
	onToggleRole,
	onAddAgent,
	onCreateCustomAgent,
	onReorder,
	barPresets,
	onToggleBar,
	onMoveInBar,
	onResetToDefaults,
	isAdding,
	isResetting,
}: AgentsSettingsSidebarProps) {
	const { t } = useLingui();
	const providerRows = useMemo(
		() =>
			buildAgentListRows(configs, barPresets).filter(
				(row) => row.kind === "provider",
			),
		[configs, barPresets],
	);
	const agentRows = useMemo<SidebarRow[]>(
		() => roles.map((role) => ({ kind: "agent", role })),
		[roles],
	);
	const sortableIds = useMemo(
		() => providerRows.map((row) => row.config.id),
		[providerRows],
	);

	const sensors = useSensors(
		useSensor(MouseSensor, { activationConstraint: { distance: 4 } }),
		useSensor(TouchSensor, {
			activationConstraint: { delay: 150, tolerance: 5 },
		}),
		useSensor(KeyboardSensor),
	);

	// Providers move only among providers with the same bar visibility: shown
	// ones reorder the bar, hidden ones the provider list.
	const handleDragEnd = (event: DragEndEvent) => {
		const { active, over } = event;
		if (!over || active.id === over.id) return;
		const moved = providerRows.find(
			(row) => row.config.id === String(active.id),
		);
		const target = providerRows.find(
			(row) => row.config.id === String(over.id),
		);
		if (!moved || !target || !sameDragBucket(moved, target)) return;
		if (moved.shownInBar) {
			onMoveInBar(moved.config, target.config);
			return;
		}
		const bucket = providerRows.filter((row) => sameDragBucket(row, moved));
		const reordered = arrayMove(
			bucket,
			bucket.indexOf(moved),
			bucket.indexOf(target),
		);
		onReorder(
			mergeSubsetOrder(
				configs.map((config) => config.id),
				reordered.map((row) => row.config.id),
			),
		);
	};

	const listHeader = (
		<>
			<button
				type="button"
				onClick={onCreateRole}
				className={settingsListItemClass(false, "gap-2 w-full text-left")}
			>
				<Plus className="size-3.5 shrink-0" />
				<span className="truncate flex-1">
					<Trans>Add agent</Trans>
				</span>
			</button>
			<DropdownMenu>
				<DropdownMenuTrigger asChild>
					<button
						type="button"
						disabled={isAdding}
						className={settingsListItemClass(false, "gap-2 w-full text-left")}
					>
						<Plus className="size-3.5 shrink-0" />
						<span className="truncate flex-1">
							<Trans>Add provider</Trans>
						</span>
					</button>
				</DropdownMenuTrigger>
				<DropdownMenuContent align="start" className="w-56">
					<DropdownMenuItem className="gap-2" onSelect={onCreateCustomAgent}>
						<Wrench className="size-4 shrink-0 text-muted-foreground" />
						<Trans>Custom provider…</Trans>
					</DropdownMenuItem>
					<DropdownMenuSeparator />
					{presets.map((preset) => (
						<DropdownMenuItem
							key={preset.presetId}
							onSelect={() => onAddAgent(preset)}
							className="gap-2"
						>
							<AgentIcon presetId={preset.presetId} className="size-4" />
							{preset.label}
						</DropdownMenuItem>
					))}
					{presets.length > 0 ? <DropdownMenuSeparator /> : null}
					<DropdownMenuItem
						onSelect={() => onResetToDefaults()}
						disabled={isResetting}
					>
						<Trans>Reset to defaults</Trans>
					</DropdownMenuItem>
				</DropdownMenuContent>
			</DropdownMenu>
		</>
	);

	return (
		<DndContext
			sensors={sensors}
			collisionDetection={closestCenter}
			onDragEnd={handleDragEnd}
		>
			<SortableContext
				items={sortableIds}
				strategy={verticalListSortingStrategy}
			>
				<SettingsListSidebar<SidebarRow>
					searchPlaceholder={t({
						message: "Filter agents...",
					})}
					searchAriaLabel={t({
						message: "Filter agents",
					})}
					listHeader={listHeader}
					groups={[
						{
							id: "agents",
							title: t({
								message: "Agents",
							}),
							rows: agentRows,
						},
						{
							id: "providers",
							title: t({
								message: "Providers",
							}),
							rows: providerRows,
						},
					]}
					filterRow={(row, q) =>
						(row.kind === "agent" ? row.role.label : row.config.label)
							.toLowerCase()
							.includes(q.toLowerCase())
					}
					getRowKey={(row) =>
						row.kind === "agent"
							? agentSelectionId(row.role.key)
							: row.config.id
					}
					emptyLabel={t({
						message: "No agents yet.",
					})}
					noMatchLabel={(q) =>
						t({
							message: `No agents match "${q}".`,
						})
					}
					renderRow={(row) =>
						row.kind === "agent" ? (
							<RoleSidebarRow
								role={row.role}
								isActive={agentSelectionId(row.role.key) === selectedAgentId}
								onSelect={() => onSelectAgent(agentSelectionId(row.role.key))}
								onToggle={(enabled) => onToggleRole(row.role, enabled)}
							/>
						) : (
							<ProviderSidebarRow
								row={row}
								isActive={row.config.id === selectedAgentId}
								onSelect={() => onSelectAgent(row.config.id)}
								onToggleBar={(visible) => onToggleBar(row.config, visible)}
							/>
						)
					}
				/>
			</SortableContext>
		</DndContext>
	);
}

interface ProviderSidebarRowProps {
	row: ProviderRow;
	isActive: boolean;
	onSelect: () => void;
	onToggleBar: (visible: boolean) => void;
}

function ProviderSidebarRow({
	row,
	isActive,
	onSelect,
	onToggleBar,
}: ProviderSidebarRowProps) {
	const { config, shownInBar } = row;
	const { t } = useLingui();
	const {
		setNodeRef,
		setActivatorNodeRef,
		attributes,
		listeners,
		isDragging,
		transform,
		transition,
	} = useSortable({ id: config.id });

	return (
		<div
			ref={setNodeRef}
			style={{
				transform: CSS.Translate.toString(transform),
				transition,
				opacity: isDragging ? 0.5 : undefined,
			}}
			className={cn("group/row relative", isDragging && "z-10")}
		>
			<button
				type="button"
				onClick={onSelect}
				className={settingsListItemClass(
					isActive,
					"gap-2 w-full text-left pr-16",
				)}
			>
				<AgentIcon
					iconId={config.iconId}
					presetId={config.presetId}
					className="size-4"
				/>
				<span className="truncate flex-1">{config.label}</span>
			</button>
			<Switch
				checked={shownInBar}
				onCheckedChange={onToggleBar}
				className="absolute right-7 top-1/2 -translate-y-1/2 scale-75"
				aria-label={t({
					message: `Show ${config.label} in the workspace bar`,
				})}
			/>
			<button
				type="button"
				ref={setActivatorNodeRef}
				{...attributes}
				{...listeners}
				className={cn(
					"absolute right-1 top-1/2 -translate-y-1/2 p-0.5 rounded text-muted-foreground/60 hover:text-foreground hover:bg-accent cursor-grab active:cursor-grabbing",
					"opacity-0 group-hover/row:opacity-100 focus-visible:opacity-100 transition-opacity",
					isDragging && "opacity-100",
				)}
				aria-label={t({
					message: "Drag to reorder",
				})}
			>
				<LuGripVertical className="size-3.5" />
			</button>
		</div>
	);
}

interface RoleSidebarRowProps {
	role: HostRole;
	isActive: boolean;
	onSelect: () => void;
	onToggle: (enabled: boolean) => void;
}

function RoleSidebarRow({
	role,
	isActive,
	onSelect,
	onToggle,
}: RoleSidebarRowProps) {
	const { t } = useLingui();
	const label = role.label;
	return (
		<div className="group/row relative">
			<button
				type="button"
				onClick={onSelect}
				className={settingsListItemClass(
					isActive,
					"gap-2 w-full text-left pr-16",
				)}
			>
				<Bot className="size-4 shrink-0 text-muted-foreground" />
				<span className="truncate flex-1">{label}</span>
			</button>
			<Switch
				checked={role.enabled}
				onCheckedChange={onToggle}
				className="absolute right-7 top-1/2 -translate-y-1/2 scale-75"
				aria-label={t({
					message: `${label} is active`,
				})}
			/>
		</div>
	);
}
