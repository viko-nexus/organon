import type { RendererContext } from "@organon/panes";
import { useCallback, useEffect, useRef, useState } from "react";
import { replayForwardedKey } from "renderer/hotkeys";
import { electronTrpcClient } from "renderer/lib/trpc-client";
import { usePageLayerCovered } from "renderer/routes/_authenticated/_dashboard/components/PageLayerShell/PageLayerAnchorContext";
import type {
	BrowserPaneData,
	PaneViewerData,
} from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/types";
import { useWorkspace } from "../../../../../../../providers/WorkspaceProvider";
import { browserRuntimeRegistry } from "../../browserRuntimeRegistry";
import { DEFAULT_BROWSER_URL } from "../../constants";
import { openLinkInNewTab } from "../../utils/openLinkInNewTab";

interface UsePersistentWebviewOptions {
	paneId: string;
	ctx: RendererContext<PaneViewerData>;
}

export function usePersistentWebview({
	paneId,
	ctx,
}: UsePersistentWebviewOptions) {
	const placeholderRef = useRef<HTMLDivElement | null>(null);
	// The registry's host layer above this pane's webview; pane UI that must
	// cover the page portals into it. Null until attached.
	const [overlayContainer, setOverlayContainer] = useState<HTMLElement | null>(
		null,
	);
	const ctxRef = useRef(ctx);
	ctxRef.current = ctx;
	const coveredRef = useRef(false);
	coveredRef.current = usePageLayerCovered();
	// Workspace scoping for the browser bridge (CLI/agent control). Read from
	// the provider, not the route: the page layer keeps panes mounted while
	// another route shows (phase 22).
	const workspaceId = useWorkspace().workspace.id;

	const paneData = ctx.pane.data as BrowserPaneData;
	// Read through a ref so attach keys on paneId alone: navigation echoes
	// updating pane data must not re-attach, but a replacePane (new paneId on
	// the same component instance — e.g. opening a link into an existing
	// browser pane) must attach with the new pane's URL, not the URL captured
	// at first mount.
	const attachUrlRef = useRef(paneData.url || DEFAULT_BROWSER_URL);
	attachUrlRef.current = paneData.url || DEFAULT_BROWSER_URL;
	const incognito = paneData.incognito === true;

	useEffect(() => {
		const placeholder = placeholderRef.current;
		if (!placeholder) return;

		browserRuntimeRegistry.attach(
			paneId,
			placeholder,
			attachUrlRef.current,
			workspaceId ?? "",
			({ url, pageTitle, faviconUrl }) => {
				const current = ctxRef.current.pane.data as BrowserPaneData;
				// Pane data is saved to disk; an incognito page stays in memory.
				if (current.incognito) return;
				if (
					current.url === url &&
					current.pageTitle === pageTitle &&
					current.faviconUrl === faviconUrl
				)
					return;
				ctxRef.current.actions.updateData({
					...current,
					url,
					pageTitle,
					faviconUrl,
				});
			},
			() => {
				void ctxRef.current.actions.close();
			},
			{ incognito },
		);
		setOverlayContainer(browserRuntimeRegistry.getOverlayContainer(paneId));

		return () => {
			browserRuntimeRegistry.detach(paneId);
			setOverlayContainer(null);
		};
	}, [paneId, workspaceId, incognito]);

	useEffect(() => {
		const newWindowSub = electronTrpcClient.browser.onNewWindow.subscribe(
			{ paneId },
			{
				onData: ({ url, background }) => {
					const ctx = ctxRef.current;
					openLinkInNewTab({
						store: ctx.store,
						tabId: ctx.tab.id,
						url,
						background,
						incognito: (ctx.pane.data as BrowserPaneData).incognito === true,
					});
				},
			},
		);
		const contextMenuSub =
			electronTrpcClient.browser.onContextMenuAction.subscribe(
				{ paneId },
				{
					onData: ({ action, url }: { action: string; url: string }) => {
						if (action === "open-in-split") {
							const incognito =
								(ctxRef.current.pane.data as BrowserPaneData).incognito ===
								true;
							ctxRef.current.actions.split("right", {
								kind: "browser",
								data: (incognito
									? { url, incognito }
									: { url }) as BrowserPaneData,
							});
						}
					},
				},
			);
		// `ctx.actions.close()` runs the standard onBeforeClose hook chain,
		// matching the renderer CLOSE_PANE hotkey path.
		const closePaneSub = electronTrpcClient.browser.onClosePane.subscribe(
			{ paneId },
			{
				onData: () => {
					// A ⌘W from a guest focused before a layer opened over it
					// must not close a pane the user cannot see (phase 22).
					if (coveredRef.current) return;
					void ctxRef.current.actions.close();
				},
			},
		);
		const reloadPaneSub = electronTrpcClient.browser.onReloadPane.subscribe(
			{ paneId },
			{
				onData: () => {
					browserRuntimeRegistry.reload(paneId);
				},
			},
		);
		// Chords the main process suppressed in the focused guest, replayed
		// onto the host document so react-hotkeys-hook picks them up.
		const keyForwardSub = electronTrpcClient.browser.onKeyForward.subscribe(
			{ paneId },
			{ onData: replayForwardedKey },
		);
		// Clicking anywhere in a pane activates it, but a click inside the
		// webview never reaches the pane's own mousedown handler — the guest is
		// a separate WebContents hoisted out of the pane tree. The main process
		// reports the guest gaining focus instead, so the pane activates itself.
		const paneFocusSub = electronTrpcClient.browser.onPaneFocus.subscribe(
			{ paneId },
			{
				onData: () => {
					ctxRef.current.actions.focus();
				},
			},
		);
		return () => {
			newWindowSub.unsubscribe();
			contextMenuSub.unsubscribe();
			closePaneSub.unsubscribe();
			reloadPaneSub.unsubscribe();
			paneFocusSub.unsubscribe();
			keyForwardSub.unsubscribe();
		};
	}, [paneId]);

	const goBack = useCallback(() => {
		browserRuntimeRegistry.goBack(paneId);
	}, [paneId]);

	const goForward = useCallback(() => {
		browserRuntimeRegistry.goForward(paneId);
	}, [paneId]);

	const reload = useCallback(() => {
		browserRuntimeRegistry.reload(paneId);
	}, [paneId]);

	const navigateTo = useCallback(
		(url: string) => {
			browserRuntimeRegistry.navigate(paneId, url);
		},
		[paneId],
	);

	return {
		placeholderRef,
		overlayContainer,
		goBack,
		goForward,
		reload,
		navigateTo,
	};
}
