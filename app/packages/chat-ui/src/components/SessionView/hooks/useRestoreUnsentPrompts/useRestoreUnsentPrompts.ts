import type { OutboxEntry } from "@organon/chat/core";
import { useChatHost } from "@organon/chat-ui/ChatHost";
import type { ComposerDraft } from "@organon/chat-ui/PromptInput";
import { useEffect, useRef } from "react";

export function useRestoreUnsentPrompts(
	draftKey: string,
	outbox: OutboxEntry[],
	draftOf: (entry: OutboxEntry) => ComposerDraft,
) {
	const { prependToDraft } = useChatHost().drafts;
	const outboxRef = useRef(outbox);
	outboxRef.current = outbox;
	const draftOfRef = useRef(draftOf);
	draftOfRef.current = draftOf;
	useEffect(
		() => () => {
			const unsent = outboxRef.current
				.filter(
					(entry) =>
						entry.state === "failed" ||
						(entry.state === "queued" && entry.attempts === 0),
				)
				.map((entry) => draftOfRef.current(entry))
				.filter(
					(draft) => draft.segments.length > 0 || draft.attachments.length > 0,
				);
			if (unsent.length > 0) prependToDraft(draftKey, unsent);
		},
		// The host entry is stable, so the cleanup still runs only on unmount or a new key.
		[draftKey, prependToDraft],
	);
}
