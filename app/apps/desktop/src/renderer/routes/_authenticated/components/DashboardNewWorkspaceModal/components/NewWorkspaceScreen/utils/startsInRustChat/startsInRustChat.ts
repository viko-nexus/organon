/**
 * The presets whose first chat launch starts in Rust's chat create (phase 13 step 7-13b), with
 * Antigravity since it joined the switch (D-116). Not Gemini CLI or Pi, which run only in a
 * terminal (D-107).
 * It mirrors `~/.organon/rust-chat-on`, which the host reads at runtime: for an agent taken off
 * that switch, Rust refuses its live picks up front with a clear error, so none is dropped
 * unseen.
 */
const RUST_CHAT_PRESETS: ReadonlySet<string> = new Set([
	"claude",
	"codex",
	"opencode",
	"agy",
]);

/**
 * Whether a new-workspace launch surely starts in Rust's chat create, the only place that takes
 * live-only models, efforts and Fast mode (phase 23 step 1d-4). Attachments and a start mode
 * send the launch to Node, which keeps to the catalog.
 */
export function startsInRustChat(launch: {
	opensAsChat: boolean;
	presetId: string | null;
	attachments: number;
	mode: string | null;
}): boolean {
	return (
		launch.opensAsChat &&
		launch.presetId !== null &&
		RUST_CHAT_PRESETS.has(launch.presetId) &&
		launch.attachments === 0 &&
		!launch.mode
	);
}
