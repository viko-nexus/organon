import "@xterm/xterm/css/xterm.css";
import { useLingui } from "@lingui/react/macro";
import { errorMessage } from "@organon/i18n/errors";
import { toast } from "@organon/ui/sonner";
import { useEffect, useRef } from "react";
import { useTerminalAppearance } from "renderer/hooks/useTerminalAppearance";
import { getHostServiceWsToken } from "renderer/lib/host-service-auth";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import {
	attachToContainer,
	createRuntime,
	disposeRuntime,
} from "renderer/lib/terminal/terminal-runtime";
import { electronTrpcClient } from "renderer/lib/trpc-client";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { COMMAND_TERMINAL_ID_PREFIX } from "shared/command-terminal";
import { createCommandSession } from "./utils/createCommandSession";
import { hostCommandTransport } from "./utils/hostCommandTransport";
import { installCommandTerminalLinks } from "./utils/installCommandTerminalLinks";

interface CommandTerminalProps {
	/** Runs in the user's shell; without one, the terminal is that shell. */
	command?: string;
	/** Folder the command starts in; the home folder when not given. */
	cwd?: string;
	onExit: (exitCode: number | null) => void;
	onOutput?: (data: string) => void;
	/** Receives a writer for sending input to the pty (queued until it exists). */
	onWriterReady?: (write: (data: string) => void) => void;
}

export function CommandTerminal({
	command,
	cwd,
	onExit,
	onOutput,
	onWriterReady,
}: CommandTerminalProps) {
	const { t } = useLingui();
	const appearance = useTerminalAppearance();
	const { waitForHostReady } = useLocalHostService();
	const hostDownMessage = t({ message: "Host service is not running" });
	const latest = useRef({
		appearance,
		hostDownMessage,
		waitForHostReady,
		command,
		cwd,
		onExit,
		onOutput,
		onWriterReady,
	});
	latest.current = {
		appearance,
		hostDownMessage,
		waitForHostReady,
		command,
		cwd,
		onExit,
		onOutput,
		onWriterReady,
	};
	const containerRef = useRef<HTMLDivElement>(null);

	useEffect(() => {
		const container = containerRef.current;
		if (!container) return;

		const paneId = `${COMMAND_TERMINAL_ID_PREFIX}${crypto.randomUUID()}`;
		const runtime = createRuntime(paneId, latest.current.appearance);
		const disposeLinks = installCommandTerminalLinks(
			runtime.terminal,
			(url) => {
				void electronTrpcClient.external.openUrl
					.mutate(url)
					.catch((error: unknown) => {
						toast.error(errorMessage(error));
					});
			},
		);
		const session = createCommandSession({
			size: { cols: runtime.terminal.cols, rows: runtime.terminal.rows },
			transport: hostCommandTransport({
				command: latest.current.command,
				cwd: latest.current.cwd,
				deps: {
					waitForHostUrl: () => latest.current.waitForHostReady(),
					sessions: (hostUrl) => getHostServiceClientByUrl(hostUrl).terminal,
					wsToken: getHostServiceWsToken,
					createSocket: (url) => new WebSocket(url),
					hostDownMessage: latest.current.hostDownMessage,
				},
			}),
			onOutput: (data) => {
				runtime.terminal.write(data);
				latest.current.onOutput?.(data);
			},
			onExit: (code) => latest.current.onExit(code),
			onError: (error) => {
				runtime.terminal.write(`\r\n${errorMessage(error)}\r\n`);
				toast.error(errorMessage(error));
			},
		});
		const input = runtime.terminal.onData(session.write);
		attachToContainer(runtime, container, () =>
			session.resize({
				cols: runtime.terminal.cols,
				rows: runtime.terminal.rows,
			}),
		);
		latest.current.onWriterReady?.(session.write);

		return () => {
			input.dispose();
			disposeLinks();
			session.dispose();
			disposeRuntime(runtime);
		};
	}, []);

	return (
		<div className="relative h-full w-full overflow-hidden">
			<div ref={containerRef} className="h-full w-full" />
		</div>
	);
}
