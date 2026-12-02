import { create } from "zustand";
import type { Command } from "./types";

interface Frame {
	command: Command;
}

export type PaletteRoot = "commands" | "switcher";

export type SwitcherOpenedVia = "hotkey" | "pill" | "command";

export const PALETTE_TOGGLE_ATTRIBUTE = "data-command-palette-toggle";

interface FrameStackState {
	open: boolean;
	root: PaletteRoot;
	frames: Frame[];
	/** Counts switcher-hotkey presses while the switcher is open; the list advances on each. */
	switcherStep: number;
	/** Armed once a further hotkey press steps while the modifier is held: releasing it then switches. */
	switcherHold: boolean;
	setOpen: (open: boolean) => void;
	openSwitcher: (options: {
		via: SwitcherOpenedVia;
		holdsModifier: boolean;
	}) => void;
	stepSwitcher: (holdsModifier: boolean) => void;
	releaseSwitcherHold: () => void;
	pushFrame: (command: Command) => void;
	popFrame: () => void;
	reset: () => void;
}

const CLOSED = {
	open: false,
	root: "commands" as const,
	frames: [],
	switcherStep: 0,
	switcherHold: false,
};

export const useFrameStackStore = create<FrameStackState>((set) => ({
	...CLOSED,
	setOpen: (open) =>
		set((_state) => {
			if (open) {
				return { open: true, root: "commands", switcherHold: false };
			}
			return CLOSED;
		}),
	openSwitcher: () =>
		set(() => {
			return {
				open: true,
				root: "switcher",
				frames: [],
				switcherStep: 0,
				switcherHold: false,
			};
		}),
	stepSwitcher: (holdsModifier) =>
		set((state) => ({
			switcherStep: state.switcherStep + 1,
			switcherHold: holdsModifier,
		})),
	releaseSwitcherHold: () => set({ switcherHold: false }),
	pushFrame: (command) =>
		set((state) => ({ frames: [...state.frames, { command }] })),
	popFrame: () => set((state) => ({ frames: state.frames.slice(0, -1) })),
	reset: () => set({ frames: [] }),
}));
