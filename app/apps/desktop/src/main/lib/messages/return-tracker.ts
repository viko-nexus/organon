/**
 * Tells a real return to the app from focus moving inside it: a window
 * focus counts only after every window was unfocused for `awayMs`.
 */
export function createReturnTracker(awayMs: number) {
	let blurredAt: number | null = null;
	return {
		blur(at: number): void {
			blurredAt = at;
		},
		focus(at: number): boolean {
			const away = blurredAt !== null && at - blurredAt >= awayMs;
			blurredAt = null;
			return away;
		},
	};
}
