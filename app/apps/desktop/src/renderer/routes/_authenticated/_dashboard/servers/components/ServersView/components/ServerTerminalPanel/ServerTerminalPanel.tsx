import { Trans, useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { useState } from "react";
import { LuTerminal, LuX } from "react-icons/lu";
import { CommandTerminal } from "renderer/routes/_authenticated/components/CommandTerminal";

/** An ssh session to one server inside Organon; closing the panel ends it. */
export function ServerTerminalPanel({
	command,
	title,
	icon,
	cwd,
	onClose,
	onEnded,
}: {
	command: string;
	/** Shown in the header instead of the command. */
	title?: string;
	icon?: React.ReactNode;
	cwd?: string;
	onClose: () => void;
	onEnded?: (exitCode: number | null) => void;
}) {
	const { t } = useLingui();
	// A key per run: a new key starts a fresh ssh.
	const [run, setRun] = useState(1);
	const [ended, setEnded] = useState(false);
	return (
		<div className="flex h-full min-w-0 flex-col bg-black/90">
			<div className="flex items-center gap-2 border-b border-white/10 px-3 py-1.5 text-xs text-white/70">
				{icon ?? <LuTerminal className="size-3.5 shrink-0" />}
				<span className="truncate font-mono" title={command}>
					{title ?? command}
				</span>
				{ended && (
					<>
						<span className="shrink-0 text-white/50">
							<Trans>Session ended</Trans>
						</span>
						<Button
							size="sm"
							variant="ghost"
							className="h-6 shrink-0 text-xs text-white/80"
							onClick={() => {
								setEnded(false);
								setRun((current) => current + 1);
							}}
						>
							<Trans>Reconnect</Trans>
						</Button>
					</>
				)}
				<Button
					size="icon"
					variant="ghost"
					className="ml-auto size-6 shrink-0 text-white/70"
					aria-label={t({ message: "Close terminal" })}
					onClick={onClose}
				>
					<LuX className="size-3.5" />
				</Button>
			</div>
			<div className="min-h-0 flex-1 p-2">
				<CommandTerminal
					key={run}
					command={command}
					cwd={cwd}
					onExit={(code) => {
						setEnded(true);
						onEnded?.(code);
					}}
				/>
			</div>
		</div>
	);
}
