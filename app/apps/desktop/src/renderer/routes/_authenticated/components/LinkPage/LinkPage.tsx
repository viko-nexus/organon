import { useLingui } from "@lingui/react/macro";
import { Spinner } from "@organon/ui/spinner";
import { useEffect, useRef, useState } from "react";
import {
	LuArrowLeft,
	LuArrowRight,
	LuExternalLink,
	LuRotateCw,
} from "react-icons/lu";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { sanitizeUrl } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/BrowserPane/sanitizeUrl";
import { LINK_BROWSER_PARTITION } from "shared/link-browser";

const NAVIGATION_EVENTS = [
	"did-navigate",
	"did-navigate-in-page",
	"page-title-updated",
	"did-start-loading",
	"did-stop-loading",
] as const;

export function LinkIconButton({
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

/**
 * A web page opened from Mail or Messages: a toolbar and its webview, in the
 * link session. The webview lives as long as this component.
 */
export function LinkPage({
	url,
	requestId,
	trailing,
	onTitle,
	editable = false,
}: {
	url: string;
	/** A new value loads `url` again in the same webview. */
	requestId?: number;
	/** Extra buttons at the end of the toolbar, such as Close. */
	trailing?: React.ReactNode;
	/** The page's title and address, whenever either changes. */
	onTitle?: (title: string, url: string) => void;
	/** The address is always a field; otherwise it turns into one when clicked. */
	editable?: boolean;
}) {
	const { t } = useLingui();
	const openUrl = electronTrpc.external.openUrl.useMutation();
	const containerRef = useRef<HTMLDivElement>(null);
	const webviewRef = useRef<Electron.WebviewTag | null>(null);
	const readyRef = useRef(false);
	const firstRequestRef = useRef(requestId);
	const onTitleRef = useRef(onTitle);
	onTitleRef.current = onTitle;
	const [draft, setDraft] = useState<string | null>(null);
	const [page, setPage] = useState({
		url,
		title: "",
		canGoBack: false,
		canGoForward: false,
		loading: true,
	});

	// biome-ignore lint/correctness/useExhaustiveDependencies: created once, with the first link
	useEffect(() => {
		const container = containerRef.current;
		if (!container) return;
		const webview = document.createElement(
			"webview",
		) as unknown as Electron.WebviewTag;
		webview.setAttribute("partition", LINK_BROWSER_PARTITION);
		webview.setAttribute("allowpopups", "");
		Object.assign(webview.style, {
			width: "100%",
			height: "100%",
			backgroundColor: "#fff",
		});
		const update = () => {
			if (!readyRef.current) return;
			const title = webview.getTitle();
			setPage({
				url: webview.getURL(),
				title,
				canGoBack: webview.canGoBack(),
				canGoForward: webview.canGoForward(),
				loading: webview.isLoading(),
			});
			onTitleRef.current?.(title, webview.getURL());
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

	useEffect(() => {
		const webview = webviewRef.current;
		if (!webview || requestId === firstRequestRef.current) return;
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
		<div className="flex h-full min-w-0 flex-col">
			<div className="flex h-10 shrink-0 items-center gap-0.5 border-b border-border px-1.5">
				<LinkIconButton
					label={t({ message: "Back" })}
					disabled={!page.canGoBack}
					onClick={() => webview()?.goBack()}
				>
					<LuArrowLeft className="size-3.5" />
				</LinkIconButton>
				<LinkIconButton
					label={t({ message: "Forward" })}
					disabled={!page.canGoForward}
					onClick={() => webview()?.goForward()}
				>
					<LuArrowRight className="size-3.5" />
				</LinkIconButton>
				<LinkIconButton
					label={t({ message: "Reload" })}
					onClick={() => webview()?.reload()}
				>
					<LuRotateCw className="size-3.5" />
				</LinkIconButton>
				{editable || draft !== null ? (
					<form
						className="mx-1 flex min-w-0 flex-1 items-center gap-1.5 rounded-md bg-muted/60 px-2 py-1 text-xs"
						onSubmit={(event) => {
							event.preventDefault();
							const view = webviewRef.current;
							if (draft?.trim() && view) {
								const target = sanitizeUrl(draft);
								// Before its first page is ready a webview takes only `src`.
								if (readyRef.current) void view.loadURL(target);
								else view.setAttribute("src", target);
							}
							(document.activeElement as HTMLElement | null)?.blur();
						}}
					>
						{page.loading && <Spinner className="size-3 shrink-0" />}
						<input
							aria-label={t({ message: "Address" })}
							value={draft ?? page.url}
							// A read-only bar turns into this field when clicked.
							ref={(node) => {
								if (node && !editable && document.activeElement !== node) {
									node.focus();
								}
							}}
							onChange={(event) => setDraft(event.target.value)}
							onFocus={(event) => {
								setDraft(page.url);
								event.target.select();
							}}
							onKeyDown={(event) => {
								if (event.key === "Escape") event.currentTarget.blur();
							}}
							onBlur={() => setDraft(null)}
							className="min-w-0 flex-1 bg-transparent text-foreground outline-none"
						/>
					</form>
				) : (
					<button
						type="button"
						aria-label={t({ message: "Edit address" })}
						className="mx-1 flex min-w-0 flex-1 cursor-text items-center gap-1.5 rounded-md bg-muted/60 px-2 py-1 text-left text-xs text-muted-foreground"
						title={page.url}
						onClick={() => setDraft(page.url)}
					>
						{page.loading && <Spinner className="size-3 shrink-0" />}
						<span className="truncate">{page.title || shownUrl}</span>
						{page.title && (
							<span className="hidden shrink truncate opacity-60 sm:inline">
								{shownUrl}
							</span>
						)}
					</button>
				)}
				<LinkIconButton
					label={t({ message: "Open in your browser" })}
					disabled={!page.url}
					onClick={() => openUrl.mutate(page.url)}
				>
					<LuExternalLink className="size-3.5" />
				</LinkIconButton>
				{trailing}
			</div>
			<div
				ref={containerRef}
				className="relative min-h-0 flex-1 bg-background"
			/>
		</div>
	);
}
