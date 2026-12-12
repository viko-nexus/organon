import { useLingui } from "@lingui/react/macro";
import { acpHarnessForPreset } from "@organon/chat/core";
import { Button } from "@organon/ui/button";
import { Label } from "@organon/ui/label";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@organon/ui/select";
import { useV2AgentConfigs } from "renderer/hooks/useV2AgentConfigs";
import type { AgentProfile } from "renderer/routes/_authenticated/hooks/useAgentProfiles";
import { AgentAvatar } from "../AgentAvatar";
import { BackupModels } from "./components/BackupModels";
import { TextRow } from "./components/TextRow";
import { brainChoices } from "./utils/brainChoices";

const DEFAULT = "default";
// OpenBot's limits (agent_profiles.rs NAME_MAX, TITLE_MAX, DESCRIPTION_MAX).
const LIMITS = { name: 80, title: 120, description: 2_000 } as const;

type Patch = Partial<
	Pick<
		AgentProfile,
		| "name"
		| "title"
		| "description"
		| "provider"
		| "model"
		| "reasoningEffort"
		| "providerAccountId"
		| "backupModels"
	>
>;

/** OpenBot's agent settings: who the agent is, then its Brain. Every row saves at once. */
export function AgentPanel({
	agent,
	hostUrl,
	onSave,
	onDelete,
}: {
	agent: AgentProfile;
	hostUrl: string | null;
	onSave: (patch: Patch) => void;
	onDelete?: () => void;
}) {
	const { t } = useLingui();
	const { data: configs } = useV2AgentConfigs(hostUrl);
	const choices = brainChoices(
		configs ?? [],
		(presetId) => Boolean(acpHarnessForPreset(presetId)),
		agent.provider,
		agent.model,
	);

	const text = (field: "name" | "title" | "description", label: string) => (
		<TextRow
			key={`${agent.id}-${field}-${agent[field]}`}
			id={`agent-${field}`}
			label={label}
			value={agent[field]}
			max={LIMITS[field]}
			multiline={field === "description"}
			required={field === "name"}
			onSave={(value) => onSave({ [field]: value })}
		/>
	);

	const select = (
		id: string,
		label: string,
		value: string | null,
		options: ReadonlyArray<{ id: string; label: string }>,
		onChange: (value: string | null) => void,
		disabled = false,
	) => (
		<div className="flex items-center justify-between gap-4">
			<Label htmlFor={id} className="text-sm">
				{label}
			</Label>
			<Select
				value={value ?? DEFAULT}
				onValueChange={(next) => onChange(next === DEFAULT ? null : next)}
				disabled={disabled}
			>
				<SelectTrigger id={id} className="w-[220px]">
					<SelectValue />
				</SelectTrigger>
				<SelectContent>
					<SelectItem value={DEFAULT}>{t({ message: "Default" })}</SelectItem>
					{options.map((option) => (
						<SelectItem key={option.id} value={option.id}>
							{option.label}
						</SelectItem>
					))}
					{value && !options.some((option) => option.id === value) && (
						<SelectItem value={value}>
							{t({ message: `${value} (not available)` })}
						</SelectItem>
					)}
				</SelectContent>
			</Select>
		</div>
	);

	return (
		<div className="flex flex-col gap-6">
			<div className="flex items-center gap-3">
				<AgentAvatar
					id={agent.id}
					name={agent.name}
					className="size-12 text-lg"
				/>
				<div className="min-w-0">
					<p className="truncate text-base font-semibold">{agent.name}</p>
					{agent.title && (
						<p className="truncate text-sm text-muted-foreground">
							{agent.title}
						</p>
					)}
				</div>
			</div>
			<section className="flex flex-col gap-3">
				{text("name", t({ message: "Name" }))}
				{text("title", t({ message: "Title" }))}
				{text("description", t({ message: "Description" }))}
			</section>
			<section className="flex flex-col gap-3">
				<h3 className="text-sm font-semibold">{t({ message: "Brain" })}</h3>
				{select(
					"agent-provider",
					t({ message: "Provider" }),
					agent.provider,
					choices.providers,
					(provider) =>
						onSave({
							provider,
							model: null,
							reasoningEffort: null,
							providerAccountId: null,
						}),
				)}
				{select(
					"agent-model",
					t({ message: "Model" }),
					agent.model,
					choices.models,
					(model) => onSave({ model, reasoningEffort: null }),
					choices.models.length === 0,
				)}
				{select(
					"agent-effort",
					t({ message: "Effort" }),
					agent.reasoningEffort,
					choices.efforts,
					(reasoningEffort) => onSave({ reasoningEffort }),
					choices.efforts.length === 0,
				)}
			</section>
			<BackupModels
				hostUrl={hostUrl}
				value={agent.backupModels}
				onSave={(backupModels) => onSave({ backupModels })}
			/>
			{onDelete && (
				<div>
					<Button variant="destructive" size="sm" onClick={onDelete}>
						{t({ message: "Delete agent" })}
					</Button>
				</div>
			)}
		</div>
	);
}
