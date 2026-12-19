import type { PortManager } from "@organon/port-scanner";
import type { TerminalAgentStore } from "../terminal-agents";
import { type RustTerminals, useRustTerminals } from "./rust-terminals";

const warn = (what: string) => (error: unknown) =>
	console.warn(`[terminal] ${what} on the Rust host failed`, error);

/**
 * Hands this process's terminals to the Rust host's layer (phase 13,
 * 6-4d-4b-2b): the terminal functions call it, the store's terminal writes go
 * there (its copy comes back over the bridge), the chats it runs are copied
 * there, and the port scanner there watches the chats' terminals.
 */
export function handTerminalsToRust({
	rust,
	store,
	ports,
	chatTerminals,
}: {
	rust: RustTerminals;
	store: TerminalAgentStore;
	ports: Pick<
		PortManager,
		"upsertSession" | "unregisterSession" | "checkOutputForHint"
	>;
	chatTerminals: ReadonlySet<string>;
}): void {
	useRustTerminals(rust);

	store.recordEvent = (input) => {
		void rust.recordEvent(input).catch(warn("recordEvent"));
	};
	store.markTerminalDisposed = (terminalId) => {
		void rust.markDisposed(terminalId).catch(warn("markDisposed"));
	};
	store.markTerminalExited = (terminalId) => {
		void rust.markExited(terminalId).catch(warn("markExited"));
	};
	const recordChatEvent = store.recordChatEvent.bind(store);
	store.recordChatEvent = (input) => {
		recordChatEvent(input);
		void rust.recordEvent(input).catch(warn("recordChatEvent"));
	};
	const updateChat = store.updateChat.bind(store);
	store.updateChat = (terminalId, patch) => {
		updateChat(terminalId, patch);
		void rust.updateChat(terminalId, patch).catch(warn("updateChat"));
	};
	const endChat = store.endChat.bind(store);
	store.endChat = (terminalId) => {
		endChat(terminalId);
		void rust.endChat(terminalId).catch(warn("endChat"));
	};

	ports.upsertSession = (terminalId, workspaceId, pid) => {
		void rust
			.portsChat(terminalId, chatTerminals.has(terminalId))
			.catch(warn("portsChat"));
		void rust
			.portsUpsert(terminalId, workspaceId, pid)
			.catch(warn("portsUpsert"));
	};
	ports.unregisterSession = (terminalId) => {
		void rust.portsUnregister(terminalId).catch(warn("portsUnregister"));
	};
	ports.checkOutputForHint = (terminalId, data) => {
		void rust.portsHint(terminalId, data).catch(warn("portsHint"));
	};
}
