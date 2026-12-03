import type { WebContents } from "electron";

type WatchedContents = Pick<
	WebContents,
	"executeJavaScript" | "isDestroyed" | "isLoading" | "isDevToolsOpened"
> & {
	on(event: "did-finish-load", listener: () => void): unknown;
	off(event: "did-finish-load", listener: () => void): unknown;
};

interface RendererIpcWatchdogOptions {
	onDead: () => void;
	intervalMs?: number;
	timeoutMs?: number;
	/** Probes in a row without an answer before `onDead`. */
	misses?: number;
}

/**
 * Calls `onDead` once when the renderer stops running messages from main
 * (`webContents.send`, webview events) while its own calls to main still
 * work, as seen on 2026-12-03. It probes again after the next page load.
 */
export function watchRendererIpc(
	contents: WatchedContents,
	{
		onDead,
		intervalMs = 15_000,
		timeoutMs = 5_000,
		misses = 2,
	}: RendererIpcWatchdogOptions,
): () => void {
	let missed = 0;
	let reported = false;
	let probing = false;

	const probe = async () => {
		if (reported || probing || contents.isDestroyed()) return;
		// A load or a paused debugger also stops answers; neither is the fault.
		if (contents.isLoading() || contents.isDevToolsOpened()) return;
		probing = true;
		let timer: ReturnType<typeof setTimeout> | undefined;
		const answered = await Promise.race([
			contents.executeJavaScript("0").then(
				() => true,
				() => true,
			),
			new Promise<boolean>((resolve) => {
				timer = setTimeout(resolve, timeoutMs, false);
			}),
		]);
		clearTimeout(timer);
		probing = false;
		missed = answered ? 0 : missed + 1;
		if (missed >= misses) {
			reported = true;
			onDead();
		}
	};

	const reset = () => {
		missed = 0;
		reported = false;
	};

	const interval = setInterval(probe, intervalMs);
	contents.on("did-finish-load", reset);
	return () => {
		clearInterval(interval);
		contents.off("did-finish-load", reset);
	};
}
