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
import { useChatModule } from "renderer/stores/chat-module";
import { AgentAvatar } from "../AgentAvatar";
import { AgentSkills } from "./components/AgentSkills";
import { BackupModels } from "./components/BackupModels";
import { BrainPicker } from "./components/BrainPicker";
import { EditableSection } from "./components/EditableSection";
import { TextRow } from "./components/TextRow";
import { brainChoices } from "./utils/brainChoices";
import { firstBadRule, ruleLines } from "./utils/ruleLines";

const DEFAULT = "default";
// The host's limits (agent_profiles.rs NAME_MAX, TITLE_MAX, DESCRIPTION_MAX, INSTRUCTIONS_MAX).
const LIMITS = {
	name: 80,
	title: 120,
	description: 2_000,
	instructions: 32_000,
} as const;
const RULE_EXAMPLE = "Bash(gh pr merge *)";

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
type LongPatch = Partial<Pick<AgentProfile, "instructions" | "rules">>;

/**
 * OpenBot's agent settings: who the agent is, what it is told and held to, then its Brain. Every
 * row saves at once, except the long texts, which have their own Save.
 */
export function AgentPanel({
	agent,
	hostUrl,
	reset,
	onSave,
	onSaveLong,
	onDelete,
}: {
	agent: AgentProfile;
	hostUrl: string | null;
	/** Changes when a save failed: the short rows show the stored text again. */
	reset: number;
	onSave: (patch: Patch) => void;
	/** Rejects when it fails, so that the draft stays open. */
	onSaveLong: (patch: LongPatch) => Promise<unknown>;
	onDelete?: () => void;
}) {
	const { t } = useLingui();
	const { data: configs } = useV2AgentConfigs(hostUrl);
	const sharedPicker = useChatModule("pickers");
	const choices = brainChoices(
		configs ?? [],
		(presetId) => Boolean(acpHarnessForPreset(presetId)),
		agent.provider,
		agent.model,
	);

	const text = (field: "name" | "title" | "description", label: string) => (
		<TextRow
			key={`${field}-${agent[field]}-${reset}`}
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
			<EditableSection
				title={t({ message: "Instructions" })}
				hint={t({
					message:
						"What this agent is told at the start of every chat. A change applies the next time a chat starts. OpenCode and Pi do not read it.",
				})}
				fields={[
					{
						id: "agent-instructions",
						label: t({ message: "Instructions" }),
						value: agent.instructions,
						max: LIMITS.instructions,
					},
				]}
				onSave={([instructions]) => onSaveLong({ instructions })}
			/>
			<EditableSection
				title={t({ message: "Rules" })}
				hint={t({
					message:
						"One Claude permission rule per line. A change applies the next time a chat starts. Codex and Antigravity cannot keep single rules, so their chats start in the mode that asks for your approval. OpenCode and Pi cannot run an agent with rules.",
				})}
				fields={[
					{
						id: "agent-rules-ask",
						label: t({ message: "Ask me first" }),
						value: agent.rules?.ask.join("\n") ?? "",
						placeholder: RULE_EXAMPLE,
						mono: true,
					},
					{
						id: "agent-rules-deny",
						label: t({ message: "Never allow" }),
						value: agent.rules?.deny.join("\n") ?? "",
						placeholder: RULE_EXAMPLE,
						mono: true,
					},
				]}
				check={(texts) => {
					const bad = firstBadRule(texts.flatMap(ruleLines));
					return (
						bad &&
						t({
							message: `"${bad}" is not a rule. Write the tool first, for example ${RULE_EXAMPLE}.`,
						})
					);
				}}
				onSave={([ask = "", deny = ""]) =>
					onSaveLong({
						rules: { ask: ruleLines(ask), deny: ruleLines(deny) },
					})
				}
			/>
			<AgentSkills
				hostUrl={hostUrl}
				agentId={agent.id}
				agentName={agent.name}
			/>
			<section className="flex flex-col gap-3">
				<h3 className="text-sm font-semibold">{t({ message: "Brain" })}</h3>
				{sharedPicker ? (
					<BrainPicker agent={agent} configs={configs ?? []} onSave={onSave} />
				) : (
					<>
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
					</>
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
