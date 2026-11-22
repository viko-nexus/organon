import { Trans } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { Spinner } from "@organon/ui/spinner";
import { useEffect, useLayoutEffect, useRef } from "react";
import {
	messagesServiceActions,
	messagesWebviews,
} from "renderer/lib/messages";
import { useMessagesRuntimeStore } from "renderer/stores/messages-runtime";
import {
	type MessagesServiceSettings,
	serviceDisplayName,
	serviceKey,
} from "shared/messages/settings";

export function MessagesServiceFrame({
	service,
	covered = false,
}: {
	service: MessagesServiceSettings;
	/** A link tab is in front of the page, so its webview stays hidden. */
	covered?: boolean;
}) {
	const key = serviceKey(service);
	const name = serviceDisplayName(service);
	const placeholderRef = useRef<HTMLDivElement>(null);
	const status = useMessagesRuntimeStore(
		(state) => state.instances[key]?.status ?? "sleeping",
	);
	const showsPage = status === "ready";

	useEffect(() => {
		const store = useMessagesRuntimeStore.getState();
		store.setShownKey(key);
		store.patch(key, { activeSince: Date.now(), backgroundWake: false });
		return () => {
			const current = useMessagesRuntimeStore.getState();
			if (current.shownKey === key) current.setShownKey(null);
			current.patch(key, { activeSince: Date.now(), backgroundWake: false });
		};
	}, [key]);

	useEffect(() => {
		const placeholder = placeholderRef.current;
		if (!placeholder) return;
		messagesWebviews.attach(key, placeholder);
		return () => messagesWebviews.detach(key);
	}, [key]);

	useLayoutEffect(() => {
		messagesWebviews.setCovered(key, covered || !showsPage);
	}, [key, showsPage, covered]);

	return (
		<div className="relative min-h-0 min-w-0 flex-1">
			<div ref={placeholderRef} className="absolute inset-0" />
			{!showsPage && (
				<div className="absolute inset-0 flex flex-col items-center justify-center gap-3 text-sm text-muted-foreground">
					{status === "failed" ? (
						<>
							<span>
								<Trans>{name} could not be loaded.</Trans>
							</span>
							<Button
								variant="outline"
								size="sm"
								onClick={() => messagesServiceActions.reload(key)}
							>
								<Trans>Try again</Trans>
							</Button>
						</>
					) : (
						<>
							<Spinner className="size-5" />
							<span>
								<Trans>Opening {name}…</Trans>
							</span>
						</>
					)}
				</div>
			)}
		</div>
	);
}
