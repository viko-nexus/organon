import { useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { Label } from "@organon/ui/label";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@organon/ui/select";
import { Switch } from "@organon/ui/switch";
import { LuArrowDown, LuArrowUp, LuX } from "react-icons/lu";
import type { AgentProfile } from "renderer/routes/_authenticated/hooks/useAgentProfiles";
import { useProviderEntries } from "renderer/routes/_authenticated/hooks/useProviderEntries";
import {
	backupItemFromKey,
	backupItemKey,
	MAX_BACKUPS,
} from "renderer/routes/_authenticated/utils/agentBackupOrder";
import { isCustomProviderKey } from "renderer/routes/_authenticated/utils/providerEntries";

type Backups = NonNullable<AgentProfile["backupModels"]>;

/**
 * OpenBot's Backup models: where this agent's chats go at a usage limit, in order, and whether
 * they ask first. Empty means the chat stays put at a limit.
 */
export function BackupModels({
	hostUrl,
	value,
	onSave,
}: {
	hostUrl: string | null;
	value: AgentProfile["backupModels"];
	onSave: (backupModels: Backups) => void;
}) {
	const { t } = useLingui();
	const { entries } = useProviderEntries(hostUrl);
	const automatic = value?.automatic ?? true;
	const keys = (value?.order ?? []).map(backupItemKey);
	const labelOf = (key: string) =>
		entries.find((entry) => entry.key === key)?.label ?? key;
	const save = (next: string[], nextAutomatic = automatic) =>
		onSave({ automatic: nextAutomatic, order: next.map(backupItemFromKey) });
	const move = (at: number, by: -1 | 1) => {
		const next = [...keys];
		const [key] = next.splice(at, 1);
		if (key === undefined) return;
		next.splice(at + by, 0, key);
		save(next);
	};
	// The host's fallback does not know custom providers.
	const addable = entries.filter(
		(entry) =>
			entry.launch &&
			!isCustomProviderKey(entry.key) &&
			!keys.includes(entry.key),
	);

	return (
		<section className="flex flex-col gap-3">
			<h3 className="text-sm font-semibold">
				{t({ message: "Backup models" })}
			</h3>
			<p className="text-xs text-muted-foreground">
				{t({
					message:
						"Where this agent's chats continue when a usage limit is reached, in this order.",
				})}
			</p>
			<div className="flex items-center justify-between gap-4">
				<Label htmlFor="agent-backup-ask" className="text-sm">
					{t({ message: "Ask before switching" })}
				</Label>
				<Switch
					id="agent-backup-ask"
					checked={!automatic}
					onCheckedChange={(ask) => save(keys, !ask)}
				/>
			</div>
			{keys.length > 0 && (
				<ol className="flex flex-col divide-y divide-border rounded-lg border border-border">
					{keys.map((key, index) => (
						<li
							key={key}
							className="flex items-center gap-2 px-3 py-1.5 text-sm"
						>
							<span className="w-4 shrink-0 text-xs tabular-nums text-muted-foreground">
								{index + 1}
							</span>
							<span className="min-w-0 flex-1 truncate">{labelOf(key)}</span>
							<Button
								variant="ghost"
								size="icon"
								className="size-7"
								aria-label={t({ message: "Move up" })}
								disabled={index === 0}
								onClick={() => move(index, -1)}
							>
								<LuArrowUp className="size-3.5" />
							</Button>
							<Button
								variant="ghost"
								size="icon"
								className="size-7"
								aria-label={t({ message: "Move down" })}
								disabled={index === keys.length - 1}
								onClick={() => move(index, 1)}
							>
								<LuArrowDown className="size-3.5" />
							</Button>
							<Button
								variant="ghost"
								size="icon"
								className="size-7"
								aria-label={t({ message: `Remove ${labelOf(key)}` })}
								onClick={() => save(keys.filter((other) => other !== key))}
							>
								<LuX className="size-3.5" />
							</Button>
						</li>
					))}
				</ol>
			)}
			{keys.length < MAX_BACKUPS && addable.length > 0 && (
				<Select value="" onValueChange={(key) => save([...keys, key])}>
					<SelectTrigger
						aria-label={t({ message: "Add backup model" })}
						className="w-[260px]"
					>
						<SelectValue placeholder={t({ message: "Add backup model" })} />
					</SelectTrigger>
					<SelectContent>
						{addable.map((entry) => (
							<SelectItem key={entry.key} value={entry.key}>
								{entry.label}
							</SelectItem>
						))}
					</SelectContent>
				</Select>
			)}
		</section>
	);
}
