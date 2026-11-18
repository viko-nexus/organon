import { useLayoutEffect } from "react";
import { useOrganonShell } from "renderer/hooks/useOrganonShell";

/** Puts `data-shell="next"` on <html>, which the `shell-next:` Tailwind variant keys on. */
export function OrganonShellSync() {
	const isOrganonShell = useOrganonShell();

	useLayoutEffect(() => {
		const root = document.documentElement;
		if (isOrganonShell) root.dataset.shell = "next";
		else delete root.dataset.shell;
	}, [isOrganonShell]);

	return null;
}
