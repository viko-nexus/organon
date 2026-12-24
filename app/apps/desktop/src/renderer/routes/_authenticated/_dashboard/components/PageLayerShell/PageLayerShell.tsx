import { useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { cn } from "@organon/ui/utils";
import {
	type KeyboardEvent,
	type ReactNode,
	Suspense,
	useLayoutEffect,
	useRef,
	useState,
} from "react";
import { LuX } from "react-icons/lu";
import { HotkeysSuspendedContext } from "renderer/hotkeys";
import { messagesWebviews } from "renderer/lib/messages";
import { browserRuntimeRegistry } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/BrowserPane/browserRuntimeRegistry";
import { Route as WorkspacePageRoute } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/page";
import { V2WorkspaceScope } from "renderer/routes/_authenticated/_dashboard/v2-workspace/components/V2WorkspaceScope";
import type { LayerPage } from "renderer/stores/page-layer";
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

const relayoutWebviews = () => {
	browserRuntimeRegistry.relayout();
	messagesWebviews.relayout();
};

const FULL_COVER: LayerInsets = { left: 0, right: 0 };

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
	children,
}: {
	workspaceId: string | null;
	page: LayerPage | null;
	children: ReactNode;
}) {
	const { t } = useLingui();
	const closeLayer = useClosePageLayer();
	const containerRef = useRef<HTMLDivElement>(null);
	const layerRef = useRef<HTMLElement>(null);
	const [anchor, setAnchor] = useState<HTMLElement | null>(null);
	const [insets, setInsets] = useState<LayerInsets>(FULL_COVER);
	const isOpen = page !== null;

	useLayoutEffect(() => {
		const container = containerRef.current;
		if (!isOpen || !container) return;
		const measure = () => {
			const next = layerInsets(
				container.getBoundingClientRect(),
				anchor?.isConnected ? anchor.getBoundingClientRect() : null,
			);
			setInsets((current) =>
				current.left === next.left && current.right === next.right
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

	// Browser panes are hoisted above the pane tree, so the covered area is
	// hidden for the registry to park them; terminals keep running under it.
	useLayoutEffect(() => {
		if (!isOpen || !anchor) return;
		anchor.style.visibility = "hidden";
		relayoutWebviews();
		return () => {
			anchor.style.visibility = "";
			relayoutWebviews();
		};
	}, [isOpen, anchor]);

	// Hoisted webviews inside the page follow the layer's moves.
	// biome-ignore lint/correctness/useExhaustiveDependencies: runs on each inset change
	useLayoutEffect(() => {
		if (isOpen) relayoutWebviews();
	}, [isOpen, insets]);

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
	const coversAll = insets.left === 0 && insets.right === 0 && !anchor;

	return (
		<div ref={containerRef} className="relative flex min-h-0 min-w-0 flex-1">
			<PageLayerAnchorContext.Provider value={setAnchor}>
				{workspaceId !== null && (
					<ContentBoundary>
						<PageLayerCoveredContext.Provider value={isOpen}>
							<HotkeysSuspendedContext.Provider value={isOpen}>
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
				<section
					ref={layerRef}
					aria-label={titles[page]}
					data-page-layer={page}
					onKeyDown={onKeyDown}
					style={{ left: insets.left, right: insets.right }}
					className={cn(
						"absolute inset-y-0 z-20 flex min-w-0 flex-col overflow-hidden bg-background",
						!coversAll && "rounded-[10px] border border-border shadow-lg",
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
							aria-label={t({ message: "Close" })}
							onClick={closeLayer}
						>
							<LuX className="size-4" />
						</Button>
					</header>
					<div className="relative flex min-h-0 min-w-0 flex-1">{children}</div>
				</section>
			)}
		</div>
	);
}
