import { useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { cn } from "@organon/ui/utils";
import {
	type KeyboardEvent,
	type ReactNode,
	Suspense,
	useEffect,
	useLayoutEffect,
	useRef,
	useState,
} from "react";
import { LuMaximize2, LuMinimize2, LuX } from "react-icons/lu";
import { HotkeysSuspendedContext } from "renderer/hotkeys";
import { messagesWebviews } from "renderer/lib/messages";
import { browserRuntimeRegistry } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/BrowserPane/browserRuntimeRegistry";
import { Route as WorkspacePageRoute } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/page";
import { V2WorkspaceScope } from "renderer/routes/_authenticated/_dashboard/v2-workspace/components/V2WorkspaceScope";
import { ResizablePanel } from "renderer/screens/main/components/ResizablePanel";
import {
	type LayerModeOverride,
	type LayerPage,
	layerWidth,
	resolveLayerMode,
	usePageLayerStore,
	usePageOpenMode,
} from "renderer/stores/page-layer";
import { ContentBoundary } from "../../../components/ContentBoundary";
import { useClosePageLayer } from "./hooks/usePageLayerNavigation";
import {
	PageLayerAnchorContext,
	PageLayerCoveredContext,
} from "./PageLayerAnchorContext";
import { type LayerInsets, layerInsets } from "./utils/layerInsets";

// The workspace route's own page, rendered here so it stays mounted while a
// layer page's route is shown over it. Code-split, so it suspends once.
const WorkspacePage = WorkspacePageRoute.options.component ?? (() => null);

interface LayerArea extends LayerInsets {
	/** Width between the insets: the space the layer may grow into. */
	available: number;
}

const NO_AREA: LayerArea = { left: 0, right: 0, available: 0 };

function isEditable(target: EventTarget): boolean {
	return (
		target instanceof HTMLElement &&
		(target.isContentEditable ||
			target instanceof HTMLInputElement ||
			target instanceof HTMLTextAreaElement ||
			target instanceof HTMLSelectElement)
	);
}

/**
 * The workspace, kept mounted, with a sidebar page shown over its center
 * area as a layer; the chat pane beside it stays visible (phase 22, D-115).
 */
export function PageLayerShell({
	workspaceId,
	page,
	covered,
	children,
}: {
	workspaceId: string | null;
	page: LayerPage | null;
	/** The workspace takes no input: a layer is shown, or about to be. */
	covered: boolean;
	children: ReactNode;
}) {
	const { t } = useLingui();
	const closeLayer = useClosePageLayer();
	const containerRef = useRef<HTMLDivElement>(null);
	const layerRef = useRef<HTMLElement>(null);
	const [anchor, setAnchor] = useState<HTMLElement | null>(null);
	const [area, setArea] = useState<LayerArea>(NO_AREA);
	const savedWidth = usePageLayerStore((state) =>
		page ? state.widths[page] : undefined,
	);
	const setWidth = usePageLayerStore((state) => state.setWidth);
	const resetWidth = usePageLayerStore((state) => state.resetWidth);
	const isOpen = page !== null;
	// The ⤢ choice lasts while its page stays open.
	const [modeOverride, setModeOverride] = useState<LayerModeOverride | null>(
		null,
	);
	if (modeOverride && modeOverride.page !== page) setModeOverride(null);
	const opensAs = usePageOpenMode(page);
	const isFullPage =
		page !== null &&
		resolveLayerMode(page, opensAs, modeOverride) === "fullPage";

	useLayoutEffect(() => {
		const container = containerRef.current;
		if (!isOpen || !container) return;
		const measure = () => {
			const box = container.getBoundingClientRect();
			const insets = layerInsets(
				box,
				anchor?.isConnected ? anchor.getBoundingClientRect() : null,
			);
			const next = {
				...insets,
				available: Math.max(0, box.width - insets.left - insets.right),
			};
			setArea((current) =>
				current.left === next.left &&
				current.right === next.right &&
				current.available === next.available
					? current
					: next,
			);
		};
		measure();
		const observer = new ResizeObserver(measure);
		observer.observe(container);
		if (anchor) observer.observe(anchor);
		return () => observer.disconnect();
	}, [isOpen, anchor]);

	// Browser panes are hoisted above the pane tree, so they leave the
	// layer's area uncovered; the rest of the workspace shows beside it.
	// The registry reads the layer's rect on each layout; the observers and
	// the re-run on a move (sidebar resize or collapse, full page) relayout.
	// biome-ignore lint/correctness/useExhaustiveDependencies: re-runs when the layer moves, which its observer cannot see
	useLayoutEffect(() => {
		const layer = layerRef.current;
		const container = containerRef.current;
		if (!isOpen || !layer || !container) return;
		browserRuntimeRegistry.setOccluder(layer);
		messagesWebviews.relayout();
		const relayout = () => {
			browserRuntimeRegistry.relayout();
			messagesWebviews.relayout();
		};
		const observer = new ResizeObserver(relayout);
		observer.observe(layer);
		observer.observe(container);
		return () => {
			observer.disconnect();
			browserRuntimeRegistry.setOccluder(null);
		};
	}, [isOpen, area.left, isFullPage]);

	// Keys go to the layer, not to a terminal left focused under it.
	useEffect(() => {
		if (isOpen) layerRef.current?.focus({ preventScroll: true });
	}, [isOpen]);

	// A click on the inert workspace beside the layer leaves focus on the
	// body; Escape still closes the layer from there.
	useEffect(() => {
		if (!isOpen) return;
		const onWindowKeyDown = (event: globalThis.KeyboardEvent) => {
			if (event.key !== "Escape" || event.defaultPrevented) return;
			if (document.activeElement !== document.body) return;
			event.preventDefault();
			closeLayer();
		};
		window.addEventListener("keydown", onWindowKeyDown);
		return () => window.removeEventListener("keydown", onWindowKeyDown);
	}, [isOpen, closeLayer]);

	const onKeyDown = (event: KeyboardEvent) => {
		if (event.key !== "Escape" || event.defaultPrevented) return;
		// Portalled menus and dialogs bubble here through React but are not
		// inside the layer, and a field's own Escape stays with the field.
		if (!layerRef.current?.contains(event.target as Node)) return;
		if (isEditable(event.target)) return;
		event.preventDefault();
		closeLayer();
	};

	const titles: Record<LayerPage, string> = {
		pullRequests: t({ message: "Pull requests" }),
		messages: t({ message: "Messages" }),
		workspaces: t({ message: "Workspaces" }),
		mail: t({ message: "Mail" }),
		servers: t({ message: "Servers" }),
		usage: t({ message: "Usage" }),
	};
	// Full page, or with no center area to follow, the layer fills the
	// content card, chat pane included.
	const fillsCard = isFullPage || !anchor;
	const width = layerWidth(savedWidth, area.available);

	return (
		<div ref={containerRef} className="relative flex min-h-0 min-w-0 flex-1">
			<PageLayerAnchorContext.Provider value={setAnchor}>
				{workspaceId !== null && (
					<ContentBoundary>
						<PageLayerCoveredContext.Provider value={covered}>
							<HotkeysSuspendedContext.Provider value={covered}>
								<V2WorkspaceScope key={workspaceId} workspaceId={workspaceId}>
									<Suspense fallback={null}>
										<WorkspacePage />
									</Suspense>
								</V2WorkspaceScope>
							</HotkeysSuspendedContext.Provider>
						</PageLayerCoveredContext.Provider>
					</ContentBoundary>
				)}
			</PageLayerAnchorContext.Provider>
			{page !== null && (
				<div
					className={cn("absolute inset-y-0 z-20 flex", fillsCard && "right-0")}
					style={{ left: fillsCard ? 0 : area.left }}
				>
					<ResizablePanel
						disabled={fillsCard}
						commitOnRelease
						width={width.width}
						minWidth={width.min}
						maxWidth={width.max}
						onWidthChange={(next) => setWidth(page, next)}
						onDoubleClickHandle={() => resetWidth(page)}
						handleSide="right"
						// The card is drawn by the section, so the whole resize
						// handle, half of it past the edge, stays grabbable.
						className="overflow-visible border-r-0"
					>
						<section
							ref={layerRef}
							tabIndex={-1}
							aria-label={titles[page]}
							data-page-layer={page}
							onKeyDown={onKeyDown}
							className={cn(
								"flex h-full min-w-0 flex-col overflow-hidden bg-background outline-none",
								anchor && "rounded-[10px] border",
								!fillsCard && "shadow-lg",
							)}
						>
							<header className="flex h-9 shrink-0 items-center gap-2 border-b border-border pr-1.5 pl-3">
								<h2 className="min-w-0 flex-1 truncate font-medium text-sm">
									{titles[page]}
								</h2>
								<Button
									variant="ghost"
									size="icon"
									className="size-7"
									// Named apart from the chat pane's own "Expand".
									aria-label={
										isFullPage
											? t({ message: "Layer" })
											: t({ message: "Full page" })
									}
									aria-pressed={isFullPage}
									onClick={() =>
										setModeOverride({
											page,
											mode: isFullPage ? "layer" : "fullPage",
										})
									}
								>
									{isFullPage ? (
										<LuMinimize2 className="size-4" />
									) : (
										<LuMaximize2 className="size-4" />
									)}
								</Button>
								<Button
									variant="ghost"
									size="icon"
									className="size-7"
									aria-label={t({ message: "Close" })}
									onClick={closeLayer}
								>
									<LuX className="size-4" />
								</Button>
							</header>
							<div className="relative flex min-h-0 min-w-0 flex-1">
								{children}
							</div>
						</section>
					</ResizablePanel>
				</div>
			)}
		</div>
	);
}
