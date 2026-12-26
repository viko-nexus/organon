import { type RefObject, useEffect, useRef } from "react";

export function useAutoStartChat({
	sessionId,
	harness,
	agentSessionId,
	attaching,
	failure,
	start,
}: {
	sessionId: string | null;
	harness: string | undefined;
	agentSessionId: string | undefined;
	attaching: RefObject<boolean>;
	failure: string | null;
	start: (harness: string, resume?: string) => Promise<boolean>;
}): void {
	const startedFor = useRef<string | null>(null);
	useEffect(() => {
		if (sessionId || attaching.current || !harness) return;
		const target = `${harness}:${agentSessionId ?? ""}`;
		// `start` changes on most renders; a failed start waits for the user, not the next render.
		if (failure !== null && startedFor.current === target) return;
		startedFor.current = target;
		void start(harness, agentSessionId);
	}, [sessionId, harness, agentSessionId, attaching, failure, start]);
}
