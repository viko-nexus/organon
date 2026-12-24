import { cn } from "@organon/ui/utils";
import {
	type ComponentPropsWithoutRef,
	forwardRef,
	type ReactNode,
} from "react";
import { HiChevronRight } from "react-icons/hi2";
import type { DashboardSidebarWorkspaceIndentation } from "../../types";

interface DashboardSidebarGroupHeaderProps
	extends ComponentPropsWithoutRef<"div"> {
	label: ReactNode;
	isCollapsed: boolean;
	onToggleCollapse: () => void;
	actions?: ReactNode;
	isEditing?: boolean;
	isDraggable?: boolean;
	/**
	 * Column the header's chevron sits in: the same one the lane's ungrouped
	 * rows use, so a folder reads as a sibling of the rows around it.
	 */
	indentation?: Exclude<DashboardSidebarWorkspaceIndentation, "grouped">;
	/**
	 * Drawn in the chevron's column, the chevron showing in its place on
	 * hover, as a project row draws its icon: a folder and a project then
	 * line up icon under icon and name under name.
	 */
	glyph?: ReactNode;
	/** Shown in the actions' place until hover, e.g. agent status. */
	status?: ReactNode;
	/**
	 * Makes the chevron column its own button for collapsing, with this
	 * label; the header's click then does whatever `onToggleCollapse` does.
	 */
	chevron?: { label: string; onToggle: () => void };
}

/** The glyph, with the chevron showing in its place on hover. */
function ChevronMark({
	glyph,
	isCollapsed,
}: {
	glyph?: ReactNode;
	isCollapsed: boolean;
}) {
	return (
		<>
			{glyph ? (
				<span className="grid place-items-center group-hover:hidden">
					{glyph}
				</span>
			) : null}
			<HiChevronRight
				className={cn(
					"size-3 text-muted-foreground transition-transform duration-150",
					glyph && "hidden group-hover:block",
					!isCollapsed && "rotate-90",
				)}
			/>
		</>
	);
}

/** Shared visual and interaction shell for every nested sidebar group. */
export const DashboardSidebarGroupHeader = forwardRef<
	HTMLDivElement,
	DashboardSidebarGroupHeaderProps
>(
	(
		{
			label,
			isCollapsed,
			onToggleCollapse,
			actions,
			isEditing = false,
			isDraggable = false,
			indentation = "workspace",
			glyph,
			status,
			chevron,
			className,
			...props
		},
		ref,
	) => (
		// biome-ignore lint/a11y/noStaticElementInteractions: The header acts as a single toggle target while preserving nested inline controls in edit mode.
		<div
			ref={ref}
			role={isEditing ? undefined : "button"}
			tabIndex={isEditing ? undefined : 0}
			onClick={isEditing ? undefined : onToggleCollapse}
			onKeyDown={
				isEditing
					? undefined
					: (event) => {
							if (event.key === "Enter" || event.key === " ") {
								event.preventDefault();
								onToggleCollapse();
							}
						}
			}
			className={cn(
				// Group containers have a 2px left accent border. Use a 6px left
				// margin so their content aligns with borderless top-level rows.
				"group ml-1.5 mr-2 flex min-h-7 items-center rounded-md py-1 pr-2 text-[13px] font-medium text-muted-foreground transition-colors hover:bg-fill-hover",
				// Mirrors DashboardSidebarExpandedWorkspaceRow's per-lane padding.
				indentation === "top-level" ? "pl-2" : "pl-6",
				className,
			)}
			{...props}
		>
			{chevron && !isEditing ? (
				<button
					type="button"
					aria-label={chevron.label}
					aria-expanded={!isCollapsed}
					onClick={(event) => {
						event.stopPropagation();
						chevron.onToggle();
					}}
					onKeyDown={(event) => event.stopPropagation()}
					className="mr-1 grid h-5 w-5 shrink-0 place-items-center rounded hover:bg-fill-hover"
				>
					<ChevronMark glyph={glyph} isCollapsed={isCollapsed} />
				</button>
			) : (
				<div
					className={cn(
						"mr-1 grid h-5 w-5 shrink-0 place-items-center",
						isDraggable && "cursor-grab active:cursor-grabbing",
					)}
				>
					<ChevronMark glyph={glyph} isCollapsed={isCollapsed} />
				</div>
			)}
			<div className="flex min-w-0 flex-1 items-center gap-1.5">{label}</div>
			{!isEditing && (
				// One action keeps the 20px slot; several sit side by side with a gap.
				<div className="ml-1 flex h-5 min-w-5 shrink-0 items-center justify-center">
					{status ? (
						<span className="flex group-hover:hidden group-has-[:focus-visible]:hidden group-has-[[data-state=open]]:hidden">
							{status}
						</span>
					) : null}
					{actions ? (
						// biome-ignore lint/a11y/noStaticElementInteractions: Nested action controls own their semantics; this wrapper isolates them from the header toggle.
						<div
							className="hidden h-full items-center justify-center gap-1.5 group-hover:flex group-has-[:focus-visible]:flex has-[[data-state=open]]:flex"
							onClick={(event) => event.stopPropagation()}
							onKeyDown={(event) => event.stopPropagation()}
						>
							{actions}
						</div>
					) : null}
				</div>
			)}
		</div>
	),
);
