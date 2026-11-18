import { Trans, useLingui } from "@lingui/react/macro";
import type { HostAgentConfig } from "@organon/host-service/settings";
import { Button } from "@organon/ui/button";
import {
	ContextMenu,
	ContextMenuContent,
	ContextMenuItem,
	ContextMenuSeparator,
	ContextMenuTrigger,
} from "@organon/ui/context-menu";
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuItem,
	DropdownMenuLabel,
	DropdownMenuSeparator,
	DropdownMenuTrigger,
} from "@organon/ui/dropdown-menu";
import { ChevronDown } from "lucide-react";
import { useEffect, useRef } from "react";
import { useDrag, useDrop } from "react-dnd";
import { HiMiniCommandLine } from "react-icons/hi2";
import type { HotkeyId } from "renderer/hotkeys";
import { HotkeyTooltip } from "renderer/hotkeys";
import { resolveV2PresetIcon } from "renderer/lib/preset-icon";
import type { V2TerminalPresetRow } from "renderer/routes/_authenticated/providers/CollectionsProvider/dashboardSidebarLocal";

const V2_PRESET_BAR_ITEM_TYPE = "V2_PRESET_BAR_ITEM";

interface V2PresetBarItemProps {
	preset: V2TerminalPresetRow;
	visibleIndex: number;
	hotkeyId?: HotkeyId;
	isDark: boolean;
	agents: HostAgentConfig[] | undefined;
	onExecutePreset: (preset: V2TerminalPresetRow) => void;
	/** Roles of the agent this preset launches; picked from the arrow. */
	roles?: HostAgentConfig[];
	onRunRole?: (role: HostAgentConfig) => void;
	onEdit: (preset: V2TerminalPresetRow) => void;
	onLocalReorder: (fromIndex: number, toIndex: number) => void;
	onPersistReorder: (presetId: string, targetVisibleIndex: number) => void;
}

export function V2PresetBarItem({
	preset,
	visibleIndex,
	hotkeyId,
	isDark,
	agents,
	onExecutePreset,
	roles = [],
	onRunRole,
	onEdit,
	onLocalReorder,
	onPersistReorder,
}: V2PresetBarItemProps) {
	const { t } = useLingui();
	const containerRef = useRef<HTMLDivElement>(null);
	const hasRoles = roles.length > 0 && onRunRole !== undefined;
	const presetName = preset.name || "default";
	const icon = resolveV2PresetIcon(preset, agents, isDark);

	const [{ isDragging }, drag] = useDrag(
		() => ({
			type: V2_PRESET_BAR_ITEM_TYPE,
			item: {
				id: preset.id,
				index: visibleIndex,
				originalIndex: visibleIndex,
			},
			collect: (monitor) => ({
				isDragging: monitor.isDragging(),
			}),
		}),
		[preset.id, visibleIndex],
	);

	const [, drop] = useDrop({
		accept: V2_PRESET_BAR_ITEM_TYPE,
		hover: (item: { id: string; index: number; originalIndex: number }) => {
			if (item.index !== visibleIndex) {
				onLocalReorder(item.index, visibleIndex);
				item.index = visibleIndex;
			}
		},
		drop: (item: { id: string; index: number; originalIndex: number }) => {
			if (item.originalIndex !== item.index) {
				onPersistReorder(item.id, item.index);
			}
		},
	});

	useEffect(() => {
		drag(drop(containerRef));
	}, [drag, drop]);

	return (
		<ContextMenu>
			<ContextMenuTrigger asChild>
				<div
					ref={containerRef}
					className={
						isDragging ? "flex items-center opacity-40" : "flex items-center"
					}
					style={{ cursor: isDragging ? "grabbing" : "grab" }}
				>
					<HotkeyTooltip id={hotkeyId}>
						<Button
							variant="ghost"
							size="sm"
							className="h-6 max-w-32 min-w-0 shrink-0 gap-2 rounded-md px-2 text-xs font-normal text-muted-foreground transition-colors hover:bg-muted/60 hover:text-foreground"
							onClick={() => onExecutePreset(preset)}
						>
							{icon ? (
								<img
									src={icon}
									alt=""
									className="size-3.5 shrink-0 object-contain opacity-90"
								/>
							) : (
								<HiMiniCommandLine className="size-3.5 shrink-0" />
							)}
							<span className="min-w-0 truncate">{presetName}</span>
						</Button>
					</HotkeyTooltip>
					{hasRoles ? (
						<DropdownMenu>
							<DropdownMenuTrigger asChild>
								<Button
									variant="ghost"
									size="sm"
									className="h-6 w-4 shrink-0 rounded-md px-0 text-muted-foreground hover:bg-muted/60 hover:text-foreground"
									aria-label={t({ message: `Roles of ${presetName}` })}
								>
									<ChevronDown className="size-3" />
								</Button>
							</DropdownMenuTrigger>
							<DropdownMenuContent align="start" className="w-52">
								<DropdownMenuItem onSelect={() => onExecutePreset(preset)}>
									<Trans>{presetName} (default)</Trans>
								</DropdownMenuItem>
								<DropdownMenuSeparator />
								<DropdownMenuLabel className="text-xs text-muted-foreground">
									<Trans>Roles</Trans>
								</DropdownMenuLabel>
								{roles.map((role) => (
									<DropdownMenuItem
										key={role.id}
										onSelect={() => onRunRole?.(role)}
									>
										{role.label}
									</DropdownMenuItem>
								))}
							</DropdownMenuContent>
						</DropdownMenu>
					) : null}
				</div>
			</ContextMenuTrigger>
			<ContextMenuContent>
				<ContextMenuItem onSelect={() => onExecutePreset(preset)}>
					<Trans>Run script</Trans>
				</ContextMenuItem>
				{hasRoles
					? roles.map((role) => (
							<ContextMenuItem key={role.id} onSelect={() => onRunRole?.(role)}>
								<Trans>Run as {role.label}</Trans>
							</ContextMenuItem>
						))
					: null}
				<ContextMenuSeparator />
				<ContextMenuItem onSelect={() => onEdit(preset)}>
					<Trans>Edit script</Trans>
				</ContextMenuItem>
			</ContextMenuContent>
		</ContextMenu>
	);
}
