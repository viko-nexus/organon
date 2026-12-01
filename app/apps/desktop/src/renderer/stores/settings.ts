import { create } from "zustand";
import { persist } from "zustand/middleware";

export type ChangesOpenTarget = "pane" | "tab";

interface Settings {
	diffStyle: "split" | "unified";
	showDiffComments: boolean;
	expandUnchanged: boolean;
	/** How the top-bar Changes button (and ⌘⇧G) opens the Changes surface:
	 * split the current tab, or focus/create a dedicated tab. */
	changesOpenTarget: ChangesOpenTarget;
	dictationEnabled: boolean;
	showOrganonAnywhereButton: boolean;
	showQuotaRings: boolean;
	/** Costs on the Usage pages: dollars, or rupiah at the owner's own rate. */
	usageCurrency: "USD" | "IDR";
	/** Rupiah per dollar; null until the owner enters it. */
	usdToIdr: number | null;
	/** Past this many context tokens a chat suggests a new chat; null is off. */
	newChatHintTokens: number | null;
	/** Keep hidden web pages loaded instead of unloading them after 10 minutes. */
	keepHiddenPagesLoaded: boolean;
}

interface SettingsStore extends Settings {
	update: <K extends keyof Settings>(key: K, value: Settings[K]) => void;
}

export const useSettings = create<SettingsStore>()(
	persist(
		(set) => ({
			diffStyle: "split",
			showDiffComments: true,
			expandUnchanged: false,
			changesOpenTarget: "pane",
			dictationEnabled: true,
			showOrganonAnywhereButton: true,
			showQuotaRings: true,
			usageCurrency: "USD",
			usdToIdr: null,
			newChatHintTokens: 300_000,
			keepHiddenPagesLoaded: false,
			update: (key, value) => set({ [key]: value }),
		}),
		{ name: "settings" },
	),
);
