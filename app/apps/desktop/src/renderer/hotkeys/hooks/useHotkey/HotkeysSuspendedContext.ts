import { createContext } from "react";

/**
 * True turns off every useHotkey below it. The page layer sets it on the
 * workspace it keeps mounted under a sidebar page (phase 22), so ⌘W and the
 * other workspace keys cannot act on panes the user cannot see. A hotkey
 * for a pane the layer leaves visible opts out with `enabledWhileSuspended`.
 */
export const HotkeysSuspendedContext = createContext(false);
