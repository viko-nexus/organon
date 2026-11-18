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
import type { HostAgentConfig } from "@organon/host-service/settings";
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
import { Plus, Wrench } from "lucide-react";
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
	groupAgentConfigs,
	mergeSubsetOrder,
	sameDragBucket,
} from "../../utils/agent-list-groups";

type AgentRow = AgentListRow<HostAgentConfig>;

interface AgentsSettingsSidebarProps {
	configs: HostAgentConfig[];
	presets: HostAgentPreset[];
	selectedAgentId: string | null;
	onSelectAgent: (id: string) => void;
	onAddAgent: (preset: HostAgentPreset) => void;
	onCreateCustomAgent: () => void;
	onReorder: (orderedIds: string[]) => void;
	/** Terminal presets, for which agents the workspace bar shows. */
	barPresets: readonly BarPresetLike[];
	onToggleBar: (config: HostAgentConfig, visible: boolean) => void;
	/** An agent shown in the bar was dragged onto another shown agent. */
	onMoveInBar: (moved: HostAgentConfig, target: HostAgentConfig) => void;
	onResetToDefaults: () => void;
	isAdding: boolean;
	isResetting: boolean;
}

export function AgentsSettingsSidebar({
	configs,
	presets,
	selectedAgentId,
	onSelectAgent,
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
	const groups = useMemo(
		() => groupAgentConfigs(configs, barPresets),
		[configs, barPresets],
	);
	const rows = useMemo(() => [...groups.roles, ...groups.providers], [groups]);
	const sortableIds = useMemo(() => rows.map((row) => row.config.id), [rows]);

	const sensors = useSensors(
		useSensor(MouseSensor, { activationConstraint: { distance: 4 } }),
		useSensor(TouchSensor, {
			activationConstraint: { delay: 150, tolerance: 5 },
		}),
		useSensor(KeyboardSensor),
	);

	// Rows move only within their own bucket (same group, same bar
	// visibility): shown agents reorder the bar, hidden ones the agent list.
	const handleDragEnd = (event: DragEndEvent) => {
		const { active, over } = event;
		if (!over || active.id === over.id) return;
		const moved = rows.find((row) => row.config.id === String(active.id));
		const target = rows.find((row) => row.config.id === String(over.id));
		if (!moved || !target || !sameDragBucket(moved, target)) return;
		if (moved.shownInBar) {
			onMoveInBar(moved.config, target.config);
			return;
		}
		const bucket = rows.filter((row) => sameDragBucket(row, moved));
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
		<DropdownMenu>
			<DropdownMenuTrigger asChild>
				<button
					type="button"
					disabled={isAdding}
					className={settingsListItemClass(false, "gap-2 w-full text-left")}
				>
					<Plus className="size-3.5 shrink-0" />
					<span className="truncate flex-1">
						<Trans>Add agent</Trans>
					</span>
				</button>
			</DropdownMenuTrigger>
			<DropdownMenuContent align="start" className="w-56">
				<DropdownMenuItem className="gap-2" onSelect={onCreateCustomAgent}>
					<Wrench className="size-4 shrink-0 text-muted-foreground" />
					<Trans>Custom agent…</Trans>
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
				<SettingsListSidebar
					searchPlaceholder={t({
						message: "Filter agents...",
					})}
					searchAriaLabel={t({
						message: "Filter agents",
					})}
					listHeader={listHeader}
					groups={[
						{
							id: "roles",
							title: t({
								message: "Roles",
							}),
							rows: groups.roles,
						},
						{
							id: "providers",
							title: t({
								message: "Providers",
							}),
							rows: groups.providers,
						},
					]}
					filterRow={(row, q) =>
						row.config.label.toLowerCase().includes(q.toLowerCase())
					}
					getRowKey={(row) => row.config.id}
					emptyLabel={t({
						message: "No agents yet.",
					})}
					noMatchLabel={(q) =>
						t({
							message: `No agents match "${q}".`,
						})
					}
					renderRow={(row) => (
						<AgentSidebarRow
							row={row}
							isActive={row.config.id === selectedAgentId}
							onSelect={() => onSelectAgent(row.config.id)}
							onToggleBar={(visible) => onToggleBar(row.config, visible)}
						/>
					)}
				/>
			</SortableContext>
		</DndContext>
	);
}

interface AgentSidebarRowProps {
	row: AgentRow;
	isActive: boolean;
	onSelect: () => void;
	onToggleBar: (visible: boolean) => void;
}

function AgentSidebarRow({
	row,
	isActive,
	onSelect,
	onToggleBar,
}: AgentSidebarRowProps) {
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
