import { useLingui } from "@lingui/react/macro";
import { Spinner } from "@organon/ui/spinner";
import { cn } from "@organon/ui/utils";
import { useEffect, useRef, useState } from "react";
import {
	LuArrowLeft,
	LuArrowRight,
	LuExternalLink,
	LuRotateCw,
	LuX,
} from "react-icons/lu";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { ResizablePanel } from "renderer/screens/main/components/ResizablePanel";
import {
	LINK_PANEL_WIDTH,
	useLinkBrowserStore,
} from "renderer/stores/link-browser";
import { LINK_BROWSER_PARTITION } from "shared/link-browser";

const NAVIGATION_EVENTS = [
	"did-navigate",
	"did-navigate-in-page",
	"page-title-updated",
	"did-start-loading",
	"did-stop-loading",
] as const;

function IconButton({
	label,
	disabled,
	onClick,
	children,
}: {
	label: string;
	disabled?: boolean;
	onClick: () => void;
	children: React.ReactNode;
}) {
	return (
		<button
			type="button"
			aria-label={label}
			title={label}
			disabled={disabled}
			onClick={onClick}
			className="flex size-7 shrink-0 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-fill-hover disabled:opacity-40 disabled:hover:bg-transparent"
		>
			{children}
		</button>
	);
}

/** A web page opened from Mail or Messages, beside the page, in Organon. */
export function LinkBrowserPanel() {
	const { t } = useLingui();
	const url = useLinkBrowserStore((state) => state.url);
	const requestId = useLinkBrowserStore((state) => state.requestId);
	const width = useLinkBrowserStore((state) => state.width);
	const setWidth = useLinkBrowserStore((state) => state.setWidth);
	const close = useLinkBrowserStore((state) => state.close);
	const openUrl = electronTrpc.external.openUrl.useMutation();
	const containerRef = useRef<HTMLDivElement>(null);
	const webviewRef = useRef<Electron.WebviewTag | null>(null);
	const readyRef = useRef(false);
	const firstRequestRef = useRef(requestId);
	const [page, setPage] = useState({
		url: url ?? "",
		title: "",
		canGoBack: false,
		canGoForward: false,
		loading: true,
	});

	// One webview per open panel; it is destroyed with the panel.
	// biome-ignore lint/correctness/useExhaustiveDependencies: created once, with the first link
	useEffect(() => {
		const container = containerRef.current;
		if (!container || !url) return;
		const webview = document.createElement(
			"webview",
		) as unknown as Electron.WebviewTag;
		webview.setAttribute("partition", LINK_BROWSER_PARTITION);
		webview.setAttribute("allowpopups", "");
		Object.assign(webview.style, { width: "100%", height: "100%" });
		const update = () => {
			if (!readyRef.current) return;
			setPage({
				url: webview.getURL(),
				title: webview.getTitle(),
				canGoBack: webview.canGoBack(),
				canGoForward: webview.canGoForward(),
				loading: webview.isLoading(),
			});
		};
		const onReady = () => {
			readyRef.current = true;
			update();
		};
		webview.addEventListener("dom-ready", onReady);
		for (const name of NAVIGATION_EVENTS)
			webview.addEventListener(name, update);
		webview.setAttribute("src", url);
		container.appendChild(webview);
		webviewRef.current = webview;
		return () => {
			webview.removeEventListener("dom-ready", onReady);
			for (const name of NAVIGATION_EVENTS) {
				webview.removeEventListener(name, update);
			}
			webview.remove();
			webviewRef.current = null;
			readyRef.current = false;
		};
	}, []);

	// A later link replaces the page in the same panel.
	useEffect(() => {
		const webview = webviewRef.current;
		if (!webview || !url || requestId === firstRequestRef.current) return;
		if (readyRef.current) void webview.loadURL(url);
		else webview.setAttribute("src", url);
	}, [url, requestId]);

	const webview = () => (readyRef.current ? webviewRef.current : null);
	let shownUrl = page.url;
	try {
		const parsed = new URL(page.url);
		shownUrl = `${parsed.host}${parsed.pathname === "/" ? "" : parsed.pathname}`;
	} catch {}

	return (
		<ResizablePanel
			width={width}
			onWidthChange={setWidth}
			minWidth={LINK_PANEL_WIDTH.min}
			maxWidth={LINK_PANEL_WIDTH.max}
			handleSide="left"
			onDoubleClickHandle={() => setWidth(LINK_PANEL_WIDTH.default)}
			className="border-l border-border"
		>
			<div className="flex h-full min-w-0 flex-col">
				<div className="flex h-10 shrink-0 items-center gap-0.5 border-b border-border px-1.5">
					<IconButton
						label={t({ message: "Back" })}
						disabled={!page.canGoBack}
						onClick={() => webview()?.goBack()}
					>
						<LuArrowLeft className="size-3.5" />
					</IconButton>
					<IconButton
						label={t({ message: "Forward" })}
						disabled={!page.canGoForward}
						onClick={() => webview()?.goForward()}
					>
						<LuArrowRight className="size-3.5" />
					</IconButton>
					<IconButton
						label={t({ message: "Reload" })}
						onClick={() => webview()?.reload()}
					>
						<LuRotateCw className="size-3.5" />
					</IconButton>
					<div
						className="mx-1 flex min-w-0 flex-1 items-center gap-1.5 rounded-md bg-muted/60 px-2 py-1 text-xs text-muted-foreground"
						title={page.url}
					>
						{page.loading && <Spinner className="size-3 shrink-0" />}
						<span className="truncate">{page.title || shownUrl}</span>
						{page.title && (
							<span className="hidden shrink truncate opacity-60 sm:inline">
								{shownUrl}
							</span>
						)}
					</div>
					<IconButton
						label={t({ message: "Open in your browser" })}
						disabled={!page.url}
						onClick={() => openUrl.mutate(page.url)}
					>
						<LuExternalLink className="size-3.5" />
					</IconButton>
					<IconButton label={t({ message: "Close" })} onClick={close}>
						<LuX className="size-3.5" />
					</IconButton>
				</div>
				<div
					ref={containerRef}
					className={cn("relative min-h-0 flex-1 bg-background")}
				/>
			</div>
		</ResizablePanel>
	);
}
