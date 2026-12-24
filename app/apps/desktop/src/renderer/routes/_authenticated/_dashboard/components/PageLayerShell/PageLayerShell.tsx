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
import { pointerPassthrough } from "renderer/lib/pointer-passthrough";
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
import { WindowChrome } from "../WindowChrome";
import { WINDOW_CHROME_BAND_CLASS } from "../WindowChrome/constants";
import { useCollapsedSidebarBand } from "../WindowChrome/hooks/useCollapsedSidebarBand";
import { WindowChromeScope } from "../WindowChromeScope";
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

function relayoutWebviews() {
	browserRuntimeRegistry.relayout();
	messagesWebviews.relayout();
}

// The drawer's slide moves a page's webview placeholder without resizing it:
// relayout on each frame of the slide (150 ms).
function followSlide() {
	const until = performance.now() + 250;
	const frame = () => {
		relayoutWebviews();
		if (performance.now() < until) requestAnimationFrame(frame);
	};
	requestAnimationFrame(frame);
}

// A webview under the pointer would swallow a resize drag's moves.
const RESIZE_PASSTHROUGH = "page-layer-resize";

// Mail's columns at their default widths, with room left for the reader.
const PAGE_MIN_WIDTH: Partial<Record<LayerPage, number>> = { mail: 800 };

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
	const savedWidth = usePageLayerStore((state) => state.width ?? undefined);
	const setWidth = usePageLayerStore((state) => state.setWidth);
	const resetWidth = usePageLayerStore((state) => state.resetWidth);
	const isOpen = page !== null;
	const isBanded = useCollapsedSidebarBand();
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

	// Webviews are hoisted out of the pane tree and laid over placeholders,
	// whose observers miss moves: relayout when the drawer moves or resizes.
	// The drawer and backdrop paint over the workspace's webviews (app DOM over
	// a z-index auto webview), so those need no cut-out and show dimmed.
	// biome-ignore lint/correctness/useExhaustiveDependencies: re-runs when the layer moves, which its observer cannot see
	useLayoutEffect(() => {
		const layer = layerRef.current;
		const container = containerRef.current;
		if (!isOpen || !layer || !container) return;
		relayoutWebviews();
		const observer = new ResizeObserver(relayoutWebviews);
		observer.observe(layer);
		observer.observe(container);
		return () => observer.disconnect();
	}, [isOpen, area.left, isFullPage]);

	// Once the layer closes, the panes it covered take input again.
	useEffect(() => {
		if (isOpen) return;
		pointerPassthrough.set(RESIZE_PASSTHROUGH, false);
		relayoutWebviews();
	}, [isOpen]);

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
	const width = layerWidth(
		savedWidth,
		area.available,
		page ? PAGE_MIN_WIDTH[page] : undefined,
	);

	return (
		<div ref={containerRef} className="relative flex min-h-0 min-w-0 flex-1">
			<PageLayerAnchorContext.Provider value={setAnchor}>
				{workspaceId !== null && (
					<ContentBoundary>
						<PageLayerCoveredContext.Provider
							value={!covered ? "none" : fillsCard ? "full" : "partial"}
						>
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
				// The covered area: the workspace up to the chat pane, or the whole
				// card in full page. Pages' webviews raise above it.
				<div
					data-browser-layer="raised"
					className="absolute inset-y-0 z-20"
					style={{
						left: fillsCard ? 0 : area.left,
						right: fillsCard ? 0 : area.right,
					}}
					onAnimationStart={followSlide}
					onAnimationEnd={relayoutWebviews}
				>
					{!fillsCard && (
						// Dims the workspace right of the drawer. App DOM paints
						// over hoisted webviews, so browser panes are dimmed too.
						<button
							type="button"
							tabIndex={-1}
							aria-label={t({ message: "Close" })}
							data-page-layer-backdrop=""
							className="absolute inset-0 cursor-default bg-black/20 animate-in fade-in-0 duration-150 motion-reduce:animate-none dark:bg-black/40"
							onClick={closeLayer}
						/>
					)}
					<ResizablePanel
						disabled={fillsCard}
						commitOnRelease
						width={width.width}
						minWidth={width.min}
						maxWidth={width.max}
						onWidthChange={setWidth}
						onResizingChange={(resizing) =>
							pointerPassthrough.set(RESIZE_PASSTHROUGH, resizing)
						}
						onDoubleClickHandle={resetWidth}
						handleSide="right"
						// The drawer is drawn by the section, so the whole resize
						// handle, half of it past the edge, stays grabbable.
						className={cn(
							"overflow-visible border-r-0",
							fillsCard
								? "absolute inset-0"
								: "absolute inset-y-0 left-0 h-auto animate-in fade-in-0 slide-in-from-left-4 duration-150 ease-out motion-reduce:animate-none",
						)}
					>
						<section
							ref={layerRef}
							tabIndex={-1}
							aria-label={titles[page]}
							data-page-layer={page}
							onKeyDown={onKeyDown}
							className={cn(
								"flex h-full min-w-0 flex-col overflow-hidden outline-none",
								fillsCard
									? "bg-background"
									: // A drawer out of the sidebar: its surface (opaque here, as it
										// sits over the workspace) and a shadow cast to the right only.
										"border-r border-border bg-sidebar shadow-[12px_0_24px_-12px_rgb(0_0_0/0.3)] dark:bg-[color-mix(in_oklab,var(--muted)_35%,var(--background))] dark:shadow-[12px_0_24px_-12px_rgb(0_0_0/0.6)]",
							)}
						>
							<header
								className={cn(
									"flex shrink-0 items-center gap-2 border-b border-border pr-1.5",
									// With the sidebar a rail, the drawer holds the window
									// controls and the sidebar toggle it covers.
									isBanded ? cn("h-12", WINDOW_CHROME_BAND_CLASS) : "h-9 pl-3",
								)}
							>
								<WindowChrome />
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
								<WindowChromeScope enabled={false}>
									{children}
								</WindowChromeScope>
							</div>
						</section>
					</ResizablePanel>
				</div>
			)}
		</div>
	);
}
