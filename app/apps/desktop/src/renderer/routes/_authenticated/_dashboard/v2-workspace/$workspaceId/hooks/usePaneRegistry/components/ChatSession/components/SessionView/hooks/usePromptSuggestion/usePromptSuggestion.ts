import type { SessionSnapshot } from "@organon/chat/core";
import { workspaceTrpc } from "@organon/workspace-client";
import { useEffect, useMemo, useRef, useState } from "react";
import { lastExchange } from "./lastExchange";

/** Hosts stamp items with their own clock; allow a little skew. */
const CLOCK_SKEW_MS = 5_000;

/**
 * A likely next prompt for the composer, made after a reply finishes while
 * this chat is open (D-71). Opening an old chat costs nothing: only a turn
 * seen running here, that completed, with a reply begun after the chat
 * opened, asks for one.
 */
export function usePromptSuggestion({
	enabled,
	agent,
	items,
	turns,
	turnRunning,
}: {
	enabled: boolean;
	agent: string | undefined;
	items: SessionSnapshot["items"];
	turns: SessionSnapshot["turns"];
	turnRunning: boolean;
}): string | null {
	const [openedAtMs] = useState(() => Date.now());
	const { mutateAsync } = workspaceTrpc.promptSuggestions.next.useMutation();
	const [result, setResult] = useState<{
		key: string;
		suggestion: string | null;
	} | null>(null);
	const sawTurnRef = useRef(false);
	if (turnRunning) sawTurnRef.current = true;
	const exchange = useMemo(
		() => (turnRunning ? null : lastExchange(items)),
		[items, turnRunning],
	);
	const exchangeRef = useRef(exchange);
	exchangeRef.current = exchange;
	const turnsRef = useRef(turns);
	turnsRef.current = turns;
	const key = exchange?.key ?? null;

	useEffect(() => {
		const current = exchangeRef.current;
		if (!enabled || !agent || !key || !current || !sawTurnRef.current) return;
		sawTurnRef.current = false;
		// A cancelled or failed turn leaves a partial reply; a reply from before
		// the chat opened is history replayed, not a new one.
		if (turnsRef.current.get(current.turnId)?.status !== "completed") return;
		if (current.startedAtMs < openedAtMs - CLOCK_SKEW_MS) return;
		setResult({ key, suggestion: null });
		// Not cancelled on cleanup: an answer for an older reply is simply not
		// shown, since the result is matched to the reply it was made for.
		mutateAsync({
			agent,
			userMessage: current.userMessage,
			agentMessage: current.agentMessage,
		})
			.then(({ suggestion }) =>
				setResult((previous) =>
					exchangeRef.current?.key === key ? { key, suggestion } : previous,
				),
			)
			.catch(() => {});
	}, [enabled, agent, key, mutateAsync, openedAtMs]);

	if (!enabled || turnRunning || !key || result?.key !== key) return null;
	return result.suggestion;
}
