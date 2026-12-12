import { useLingui } from "@lingui/react/macro";
import { acpHarnessForPreset } from "@organon/chat/core";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@organon/ui/select";
import { useState } from "react";
import { LuSlidersHorizontal } from "react-icons/lu";
import { useV2AgentConfigs } from "renderer/hooks/useV2AgentConfigs";
import {
	readDefaultChatAgent,
	saveDefaultChatAgent,
} from "renderer/lib/default-chat-agent";
import { chatProviderChoices } from "./utils/chatProviderChoices";

const LAST_USED = "last-used";

/** OpenBot's Default provider card: the provider new chats start with. */
export function DefaultProviderCard({ hostUrl }: { hostUrl: string | null }) {
	const { t } = useLingui();
	const { data: configs } = useV2AgentConfigs(hostUrl);
	const [stored, setStored] = useState(readDefaultChatAgent());
	const choices = chatProviderChoices(configs ?? [], (presetId) =>
		Boolean(acpHarnessForPreset(presetId)),
	);
	// A default that no longer opens as a chat is skipped by the launcher too.
	const value = choices.some((choice) => choice.presetId === stored)
		? (stored as string)
		: LAST_USED;

	return (
		<div className="flex items-center justify-between gap-6 rounded-lg border border-border px-4 py-3">
			<div className="min-w-0 space-y-0.5">
				<p className="text-sm font-medium">
					{t({ message: "Default provider" })}
				</p>
				<p className="text-xs text-muted-foreground">
					{t({ message: "New chats start with this provider." })}
				</p>
			</div>
			<Select
				value={value}
				onValueChange={(next) => {
					const presetId = next === LAST_USED ? undefined : next;
					setStored(presetId);
					saveDefaultChatAgent(presetId ?? null);
				}}
			>
				<SelectTrigger
					aria-label={t({ message: "Default provider" })}
					className="w-[200px] gap-2"
				>
					<LuSlidersHorizontal className="size-3.5 shrink-0" />
					<SelectValue />
				</SelectTrigger>
				<SelectContent>
					<SelectItem value={LAST_USED}>
						{t({ message: "Last used" })}
					</SelectItem>
					{choices.map((choice) => (
						<SelectItem key={choice.presetId} value={choice.presetId}>
							{choice.label}
						</SelectItem>
					))}
				</SelectContent>
			</Select>
		</div>
	);
}
