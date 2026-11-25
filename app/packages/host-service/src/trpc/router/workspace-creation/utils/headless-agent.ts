import { execFile, spawn } from "node:child_process";
import { tmpdir } from "node:os";
import { quoteSingleShell } from "@organon/shared/agent-prompt-launch";

const DEFAULT_TIMEOUT_MS = 20_000;
const CLEANUP_TIMEOUT_MS = 750;
const TASKKILL_TIMEOUT_MS = 500;

/**
 * Runs an agent CLI once with a prompt and returns what it printed, or null
 * when it failed, timed out or was aborted. Used to name workspaces and to
 * suggest a chat's next prompt.
 */
export function runHeadlessAgent(
	command: string,
	prompt: string,
	{
		signal,
		label,
		timeoutMs = DEFAULT_TIMEOUT_MS,
	}: { signal?: AbortSignal; label: string; timeoutMs?: number },
): Promise<string | null> {
	if (signal?.aborted) return Promise.resolve(null);
	const shell =
		process.env.SHELL ||
		(process.platform === "darwin" ? "/bin/zsh" : "/bin/bash");
	// Login shell so the agent binary resolves like it does in the user's
	// terminal (nvm/bun-global paths a GUI-launched host-service lacks).
	// cwd is a scratch dir: the agent must not pick up repo context or act on
	// files.
	const shellCommand = `${command} ${quoteSingleShell(prompt)}`;

	// The CLIs prefer provider keys in the environment over their own stored
	// auth (claude disables its claude.ai login when ANTHROPIC_API_KEY is
	// set). Strip them so the agent runs with the credentials the user
	// actually signed the CLI in with.
	const env = { ...process.env };
	delete env.ANTHROPIC_API_KEY;
	delete env.OPENAI_API_KEY;

	return new Promise<string | null>((resolve) => {
		const child = spawn(shell, ["-lc", shellCommand], {
			cwd: tmpdir(),
			env,
			detached: process.platform !== "win32",
			stdio: ["ignore", "pipe", "pipe"],
		});
		let stdout = "";
		let stderr = "";
		let settled = false;
		let stopping = false;
		let cleanupTimer: ReturnType<typeof setTimeout> | undefined;
		const settle = (value: string | null) => {
			if (settled) return;
			settled = true;
			clearTimeout(timer);
			clearTimeout(cleanupTimer);
			signal?.removeEventListener("abort", stop);
			resolve(value);
		};
		const stop = () => {
			if (settled || stopping) return;
			stopping = true;
			cleanupTimer = setTimeout(() => {
				child.stdout.destroy();
				child.stderr.destroy();
				child.unref();
				settle(null);
			}, CLEANUP_TIMEOUT_MS);
			if (!child.pid) {
				settle(null);
				return;
			}
			if (process.platform === "win32") {
				execFile(
					"taskkill",
					["/pid", String(child.pid), "/T", "/F"],
					{ timeout: TASKKILL_TIMEOUT_MS },
					(error) => {
						if (error) child.kill("SIGKILL");
					},
				);
			} else {
				try {
					process.kill(-child.pid, "SIGKILL");
				} catch (error) {
					if ((error as NodeJS.ErrnoException).code !== "ESRCH") {
						console.warn(`[${label}] process group cleanup failed:`, error);
						child.kill("SIGKILL");
					}
				}
			}
		};
		const timer = setTimeout(() => {
			console.warn(`[${label}] timed out after ${timeoutMs}ms`);
			stop();
		}, timeoutMs);
		signal?.addEventListener("abort", stop, { once: true });
		child.stdout.on("data", (chunk: Buffer) => {
			stdout += chunk.toString();
		});
		child.stderr.on("data", (chunk: Buffer) => {
			stderr += chunk.toString();
		});
		child.on("error", (error) => {
			console.warn(`[${label}] spawn failed:`, error);
			settle(null);
		});
		child.on("close", (code) => {
			if (code !== 0 && !stopping) {
				console.warn(
					`[${label}] exit ${code}; stderr tail: ${stderr.slice(-500)}; stdout tail: ${stdout.slice(-200)}`,
				);
			}
			settle(code === 0 && !stopping ? stdout : null);
		});
	});
}
