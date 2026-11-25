import type { SessionSnapshot } from "@organon/chat/core";
import { workspaceTrpc } from "@organon/workspace-client";
import { useEffect, useMemo, useRef, useState } from "react";
import { lastExchange } from "./lastExchange";

/**
 * A likely next prompt for the composer, made after a reply finishes while
 * this chat is open (D-71). Opening an old chat costs nothing: only a turn
 * seen running here asks for one.
 */
export function usePromptSuggestion({
	enabled,
	agent,
	items,
	turnRunning,
}: {
	enabled: boolean;
	agent: string | undefined;
	items: SessionSnapshot["items"];
	turnRunning: boolean;
}): string | null {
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
	const key = exchange?.key ?? null;

	useEffect(() => {
		const current = exchangeRef.current;
		if (!enabled || !agent || !key || !current || !sawTurnRef.current) return;
		sawTurnRef.current = false;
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
	}, [enabled, agent, key, mutateAsync]);

	if (!enabled || turnRunning || !key || result?.key !== key) return null;
	return result.suggestion;
}
