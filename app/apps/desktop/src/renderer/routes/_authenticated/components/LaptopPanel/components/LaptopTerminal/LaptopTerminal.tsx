import { Trans } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { useState } from "react";
import { CommandTerminal } from "renderer/routes/_authenticated/components/CommandTerminal";

/** The user's shell in their home folder; it ends when the tab closes. */
export function LaptopTerminal() {
	// A key per shell: a new key starts a fresh one.
	const [run, setRun] = useState(1);
	const [ended, setEnded] = useState(false);
	return (
		<div className="flex h-full min-w-0 flex-col">
			{ended && (
				<div className="flex shrink-0 items-center gap-2 border-b border-border px-3 py-1.5 text-xs text-muted-foreground">
					<Trans>Session ended</Trans>
					<Button
						size="sm"
						variant="ghost"
						className="h-6 text-xs"
						onClick={() => {
							setEnded(false);
							setRun((current) => current + 1);
						}}
					>
						<Trans>New shell</Trans>
					</Button>
				</div>
			)}
			<div className="min-h-0 flex-1 p-2">
				<CommandTerminal key={run} onExit={() => setEnded(true)} />
			</div>
		</div>
	);
}
