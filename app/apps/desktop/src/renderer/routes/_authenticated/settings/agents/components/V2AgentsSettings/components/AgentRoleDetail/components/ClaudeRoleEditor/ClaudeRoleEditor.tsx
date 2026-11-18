import { Trans, useLingui } from "@lingui/react/macro";
import type { ClaudeRoleState } from "@organon/host-service/settings";
import { errorMessage } from "@organon/i18n/errors";
import {
	AlertDialog,
	AlertDialogAction,
	AlertDialogCancel,
	AlertDialogContent,
	AlertDialogDescription,
	AlertDialogFooter,
	AlertDialogHeader,
	AlertDialogTitle,
	AlertDialogTrigger,
} from "@organon/ui/alert-dialog";
import { Badge } from "@organon/ui/badge";
import { Button } from "@organon/ui/button";
import { Checkbox } from "@organon/ui/checkbox";
import { Input } from "@organon/ui/input";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@organon/ui/select";
import { toast } from "@organon/ui/sonner";
import { Textarea } from "@organon/ui/textarea";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { RotateCcw } from "lucide-react";
import { useEffect, useState } from "react";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { getHostServiceUnavailableMessage } from "renderer/lib/host-service-unavailable";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { Section, StackedField } from "../../../AgentFormControls";
import { SKILL_NAME, skillRows } from "../../utils/claude-role";

type MemoryChoice = "off" | "local" | "project" | "user";

interface Draft {
	persona: string;
	skills: string[];
	memory: MemoryChoice;
}

function toDraft(state: ClaudeRoleState): Draft {
	return {
		persona: state.persona,
		skills: state.skills,
		memory: state.memory ?? "off",
	};
}

function sameDraft(a: Draft, b: Draft): boolean {
	return (
		a.persona.trim() === b.persona.trim() &&
		a.memory === b.memory &&
		a.skills.join("\n") === b.skills.join("\n")
	);
}

interface ClaudeRoleEditorProps {
	/** The Claude Code agent name the role launches with `--agent`. */
	agentName: string;
}

/** Persona, skills and memory of a Claude Code role agent file. */
export function ClaudeRoleEditor({ agentName }: ClaudeRoleEditorProps) {
	const { t } = useLingui();
	const hostService = useLocalHostService();
	const { activeHostUrl } = hostService;
	const queryClient = useQueryClient();
	const roleKey = ["claude-role", activeHostUrl, agentName];

	const client = () => {
		if (!activeHostUrl) {
			throw new Error(
				getHostServiceUnavailableMessage(hostService, { action: "saveAgent" }),
			);
		}
		return getHostServiceClientByUrl(activeHostUrl).settings.claudeRoles;
	};

	const roleQuery = useQuery({
		queryKey: roleKey,
		queryFn: () => client().get.query({ name: agentName }),
		enabled: Boolean(activeHostUrl),
	});
	const skillsQuery = useQuery({
		queryKey: ["claude-skills", activeHostUrl],
		queryFn: () => client().skills.query(),
		enabled: Boolean(activeHostUrl),
	});

	const role = roleQuery.data;
	const [draft, setDraft] = useState<Draft | null>(null);
	const [skillFilter, setSkillFilter] = useState("");

	useEffect(() => {
		if (role) setDraft(toDraft(role));
	}, [role]);

	const onSaved = (next: ClaudeRoleState) => {
		queryClient.setQueryData(roleKey, next);
		setDraft(toDraft(next));
	};

	const saveMutation = useMutation({
		mutationFn: (value: Draft) =>
			client().save.mutate({
				name: agentName,
				persona: value.persona,
				skills: value.skills,
				memory: value.memory === "off" ? null : value.memory,
			}),
		onSuccess: (next) => {
			onSaved(next);
			toast.success(t({ message: "Role saved" }));
		},
		onError: (err) =>
			toast.error(errorMessage(err, t({ message: "Failed to save" }))),
	});

	const resetMutation = useMutation({
		mutationFn: () => client().reset.mutate({ name: agentName }),
		onSuccess: (next) => {
			onSaved(next);
			toast.success(t({ message: "Role reset to default" }));
		},
		onError: (err) =>
			toast.error(errorMessage(err, t({ message: "Failed to reset" }))),
	});

	if (roleQuery.isError) {
		return (
			<Section title={t({ message: "Claude agent" })}>
				<p className="text-sm text-destructive">
					{errorMessage(
						roleQuery.error,
						t({ message: "Failed to read the agent file" }),
					)}
				</p>
			</Section>
		);
	}
	if (!role || !draft) {
		return (
			<Section title={t({ message: "Claude agent" })}>
				<p className="text-sm text-muted-foreground">
					<Trans>Loading…</Trans>
				</p>
			</Section>
		);
	}

	const dirty = !sameDraft(draft, toDraft(role));
	const agentPath = role.agentPath;
	const selectedCount = draft.skills.length;
	const rows = skillRows(skillsQuery.data ?? [], draft.skills, skillFilter);
	const typedSkill = skillFilter.trim();
	const canAddTyped =
		SKILL_NAME.test(typedSkill) &&
		!draft.skills.includes(typedSkill) &&
		!rows.some((row) => row.name === typedSkill);

	const toggleSkill = (name: string, checked: boolean) => {
		setDraft({
			...draft,
			skills: checked
				? [...draft.skills, name]
				: draft.skills.filter((skill) => skill !== name),
		});
	};

	const addTypedSkill = () => {
		if (!canAddTyped) return;
		toggleSkill(typedSkill, true);
		setSkillFilter("");
	};

	return (
		<Section title={t({ message: "Claude agent" })}>
			<div className="flex flex-wrap items-center gap-2 -mt-1">
				<p className="font-mono text-xs text-muted-foreground break-all">
					{role.agentPath}
				</p>
				{role.customized ? (
					<Badge variant="secondary">
						<Trans>Customized</Trans>
					</Badge>
				) : null}
				{!role.exists ? (
					<Badge variant="outline">
						<Trans>Not created yet</Trans>
					</Badge>
				) : null}
			</div>

			<StackedField
				label={t({ message: "Persona" })}
				hint={t({
					message:
						"Markdown. It replaces Claude Code's system prompt for this role; CLAUDE.md files still load.",
				})}
				htmlFor={`role-persona-${agentName}`}
			>
				<Textarea
					id={`role-persona-${agentName}`}
					className="font-mono text-xs min-h-72 max-h-[32rem]"
					value={draft.persona}
					onChange={(e) => setDraft({ ...draft, persona: e.target.value })}
				/>
			</StackedField>

			<StackedField
				label={t({ message: "Skills" })}
				hint={t({
					message:
						"Loaded at the start of every session of this role. Other installed skills stay available when needed.",
				})}
				htmlFor={`role-skill-filter-${agentName}`}
			>
				<div className="flex gap-2">
					<Input
						id={`role-skill-filter-${agentName}`}
						className="font-mono"
						placeholder={t({ message: "Filter, or type a skill name to add" })}
						value={skillFilter}
						onChange={(e) => setSkillFilter(e.target.value)}
						onKeyDown={(e) => {
							if (e.key === "Enter") {
								e.preventDefault();
								addTypedSkill();
							}
						}}
					/>
					<Button
						variant="outline"
						size="sm"
						className="shrink-0 h-9"
						disabled={!canAddTyped}
						onClick={addTypedSkill}
					>
						<Trans>Add</Trans>
					</Button>
				</div>
				<div className="max-h-64 overflow-y-auto rounded-md border divide-y">
					{rows.length === 0 ? (
						<p className="px-3 py-2 text-xs text-muted-foreground">
							<Trans>No skills match.</Trans>
						</p>
					) : (
						rows.map((row) => (
							<div
								key={row.name}
								className="flex items-center gap-2 px-3 py-1.5 hover:bg-accent/50"
							>
								<Checkbox
									id={`role-skill-${agentName}-${row.name}`}
									checked={row.checked}
									onCheckedChange={(value) =>
										toggleSkill(row.name, value === true)
									}
								/>
								<label
									htmlFor={`role-skill-${agentName}-${row.name}`}
									className="flex-1 cursor-pointer font-mono text-xs"
								>
									{row.name}
								</label>
							</div>
						))
					)}
				</div>
				<p className="text-xs text-muted-foreground">
					<Trans>{selectedCount} selected</Trans>
				</p>
			</StackedField>

			<StackedField
				label={t({ message: "Memory", context: "what a role agent learns" })}
				hint={t({
					message:
						"What the role learns is kept between sessions. Local and project memory live in each project's .claude folder.",
				})}
			>
				<Select
					value={draft.memory}
					onValueChange={(value) =>
						setDraft({ ...draft, memory: value as MemoryChoice })
					}
				>
					<SelectTrigger
						className="w-full"
						aria-label={t({
							message: "Memory",
							context: "what a role agent learns",
						})}
					>
						<SelectValue />
					</SelectTrigger>
					<SelectContent>
						<SelectItem value="local">
							{t({ message: "This project, kept out of git (local)" })}
						</SelectItem>
						<SelectItem value="project">
							{t({ message: "This project, shared in git (project)" })}
						</SelectItem>
						<SelectItem value="user">
							{t({ message: "All projects (user)" })}
						</SelectItem>
						<SelectItem value="off">{t({ message: "Off" })}</SelectItem>
					</SelectContent>
				</Select>
			</StackedField>

			<div className="flex items-center justify-end gap-2">
				<Button
					variant="ghost"
					size="sm"
					disabled={!dirty || saveMutation.isPending}
					onClick={() => setDraft(toDraft(role))}
				>
					<Trans>Discard</Trans>
				</Button>
				<Button
					size="sm"
					disabled={!dirty || saveMutation.isPending}
					onClick={() => saveMutation.mutate(draft)}
				>
					<Trans>Save</Trans>
				</Button>
			</div>

			{role.hasDefault ? (
				<div className="flex items-center justify-between gap-8 pt-2">
					<div className="min-w-0 flex-1">
						<div className="text-sm font-medium">
							<Trans>Reset to default</Trans>
						</div>
						<p className="text-sm text-muted-foreground mt-0.5">
							<Trans>
								Puts back the persona, skills, memory and permission rules
								Organon ships for this role.
							</Trans>
						</p>
					</div>
					<AlertDialog>
						<AlertDialogTrigger asChild>
							<Button
								variant="outline"
								size="sm"
								disabled={resetMutation.isPending}
								className="shrink-0 gap-1.5"
							>
								<RotateCcw className="size-3.5" />
								<Trans>Reset</Trans>
							</Button>
						</AlertDialogTrigger>
						<AlertDialogContent>
							<AlertDialogHeader>
								<AlertDialogTitle>
									<Trans>Reset {agentName} to default?</Trans>
								</AlertDialogTitle>
								<AlertDialogDescription>
									<Trans>
										This overwrites {agentPath} and its permission rules file.
										Memory the role already recorded is kept.
									</Trans>
								</AlertDialogDescription>
							</AlertDialogHeader>
							<AlertDialogFooter>
								<AlertDialogCancel>
									<Trans>Cancel</Trans>
								</AlertDialogCancel>
								<AlertDialogAction onClick={() => resetMutation.mutate()}>
									<Trans>Reset to default</Trans>
								</AlertDialogAction>
							</AlertDialogFooter>
						</AlertDialogContent>
					</AlertDialog>
				</div>
			) : null}
		</Section>
	);
}
