import { useLingui } from "@lingui/react/macro";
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
} from "@organon/ui/alert-dialog";
import { Badge } from "@organon/ui/badge";
import { Button } from "@organon/ui/button";
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogHeader,
	DialogTitle,
} from "@organon/ui/dialog";
import { toast } from "@organon/ui/sonner";
import { Switch } from "@organon/ui/switch";
import { Tabs, TabsList, TabsTrigger } from "@organon/ui/tabs";
import { TRPCClientError } from "@trpc/client";
import { useState } from "react";
import { LuFolderPlus, LuX } from "react-icons/lu";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { type AgentSkill, useAgentSkills } from "../../hooks/useAgentSkills";

type Confirm =
	| { kind: "remove"; skill: AgentSkill }
	| { kind: "replace"; path: string };

/** The host's rule for a skill's name; a folder named otherwise is only listed. */
const NAME = /^[a-z0-9]+(-[a-z0-9]+)*$/;

/** The host's answer when a skill changed by hand would be lost. */
const needsYes = (error: unknown) =>
	error instanceof TRPCClientError &&
	error.data?.code === "PRECONDITION_FAILED";

/** OpenBot's skills dialog: what an agent has, each with a switch, and adding one from a folder. */
export function AgentSkillsDialog({
	open,
	onOpenChange,
	hostUrl,
	agentId,
	agentName,
}: {
	open: boolean;
	onOpenChange: (open: boolean) => void;
	hostUrl: string | null;
	agentId: string;
	agentName: string;
}) {
	const { t } = useLingui();
	const { list, install, setEnabled, remove } = useAgentSkills(
		hostUrl,
		agentId,
	);
	const selectDirectory = electronTrpc.window.selectDirectory.useMutation();
	const [onlyEnabled, setOnlyEnabled] = useState(false);
	const [confirm, setConfirm] = useState<Confirm | null>(null);
	const busy =
		selectDirectory.isPending ||
		install.isPending ||
		setEnabled.isPending ||
		remove.isPending;
	const shown = (list.data?.skills ?? []).filter(
		(skill) => skill.enabled || !onlyEnabled,
	);
	const limit = list.data?.limit ?? 0;
	const installed = new Set(
		list.data?.skills
			.filter((skill) => skill.state !== "own")
			.map((skill) => skill.slug),
	);
	const full = !!list.data && installed.size >= limit;
	const fail = (error: unknown) => toast.error(errorMessage(error));

	const add = (path: string, replaceModified: boolean) =>
		install.mutate(
			{ path, replaceModified },
			{
				onSuccess: () => setConfirm(null),
				onError: (error) => {
					if (needsYes(error)) setConfirm({ kind: "replace", path });
					else fail(error);
				},
			},
		);
	const addFromFolder = async () => {
		try {
			const { path } = await selectDirectory.mutateAsync({
				title: t({ message: "Choose a skill folder" }),
			});
			if (path) add(path, false);
		} catch (error) {
			fail(error);
		}
	};
	const confirmed = () => {
		if (confirm?.kind === "replace") add(confirm.path, true);
		if (confirm?.kind !== "remove") return;
		const { slug, enabled } = confirm.skill;
		remove.mutate(
			{ slug, enabled, removeModified: isChanged(confirm.skill) },
			{ onSettled: () => setConfirm(null), onError: fail },
		);
	};

	const states: Record<AgentSkill["state"], string | null> = {
		installed: null,
		modified: t({ message: "Changed by hand" }),
		"needs-repair": t({ message: "Files missing" }),
		own: t({ message: "Not installed by Organon" }),
	};
	const removing = confirm?.kind === "remove" ? confirm.skill : null;

	return (
		<>
			<Dialog
				modal
				open={open}
				onOpenChange={(next) => {
					// A click or Escape in the confirmation reaches this dialog too.
					if (next || (!busy && !confirm)) onOpenChange(next);
				}}
			>
				<DialogContent className="sm:max-w-[560px]">
					<DialogHeader>
						<DialogTitle>
							{t({ message: `Skills of ${agentName}` })}
						</DialogTitle>
						<DialogDescription>
							{t({
								message:
									"A skill is a folder with a SKILL.md file. Adding one with the same name updates it.",
							})}
						</DialogDescription>
					</DialogHeader>
					<div className="flex items-center justify-between gap-4">
						<Tabs
							value={onlyEnabled ? "enabled" : "all"}
							onValueChange={(tab) => setOnlyEnabled(tab === "enabled")}
						>
							<TabsList>
								<TabsTrigger value="all">{t({ message: "All" })}</TabsTrigger>
								<TabsTrigger value="enabled">
									{t({ message: "Enabled" })}
								</TabsTrigger>
							</TabsList>
						</Tabs>
						<Button
							size="sm"
							variant="outline"
							className="gap-1.5"
							disabled={busy || !list.data}
							onClick={addFromFolder}
						>
							<LuFolderPlus className="size-3.5" />
							{t({ message: "Add from folder…" })}
						</Button>
					</div>
					{full && (
						<p className="text-sm text-muted-foreground">
							{t({
								message: `This agent has all ${limit} skills it can have. Remove one to add another.`,
							})}
						</p>
					)}
					{list.isError ? (
						<p role="alert" className="text-sm text-destructive">
							{errorMessage(
								list.error,
								t({ message: "Skills could not be loaded." }),
							)}
						</p>
					) : shown.length === 0 ? (
						<p className="py-6 text-center text-sm text-muted-foreground">
							{list.isPending
								? t({ message: "Loading…" })
								: onlyEnabled && list.data.skills.length > 0
									? t({ message: "No skill is on." })
									: t({ message: "This agent has no skills yet." })}
						</p>
					) : (
						<ul className="flex max-h-[50vh] flex-col divide-y divide-border overflow-y-auto rounded-lg border border-border">
							{shown.map((skill) => (
								<li
									key={`${skill.slug}-${skill.enabled}`}
									className="flex items-center gap-3 px-3 py-2"
								>
									<div className="min-w-0 flex-1">
										<div className="flex items-center gap-2">
											<span className="truncate text-sm font-medium">
												{skill.slug}
											</span>
											{states[skill.state] && (
												<Badge variant="outline">{states[skill.state]}</Badge>
											)}
										</div>
										<p
											className={
												skill.problem
													? "text-xs text-destructive"
													: "line-clamp-2 text-xs text-muted-foreground"
											}
										>
											{skill.problem ?? skill.description}
										</p>
									</div>
									{NAME.test(skill.slug) && (
										<>
											<Switch
												aria-label={skill.slug}
												checked={skill.enabled}
												disabled={
													busy ||
													(skill.state === "needs-repair" && !skill.description)
												}
												onCheckedChange={(enabled) =>
													setEnabled.mutate(
														{ slug: skill.slug, enabled },
														{ onError: fail },
													)
												}
											/>
											<Button
												variant="ghost"
												size="icon"
												className="size-7"
												aria-label={t({
													message: `Remove skill ${skill.slug}`,
												})}
												disabled={busy}
												onClick={() => setConfirm({ kind: "remove", skill })}
											>
												<LuX className="size-3.5" />
											</Button>
										</>
									)}
								</li>
							))}
						</ul>
					)}
				</DialogContent>
			</Dialog>
			<AlertDialog
				open={confirm !== null}
				onOpenChange={(next) => !next && !busy && setConfirm(null)}
			>
				<AlertDialogContent>
					<AlertDialogHeader>
						<AlertDialogTitle>
							{removing
								? t({ message: `Remove skill ${removing.slug}?` })
								: t({ message: "Replace the skill this agent has?" })}
						</AlertDialogTitle>
						<AlertDialogDescription>
							{removing
								? isChanged(removing)
									? t({
											message:
												"It was changed by hand or not installed by Organon. Its files are deleted and cannot be brought back.",
										})
									: t({ message: "Its files are deleted from this agent." })
								: t({
										message: "It was changed by hand. Those changes are lost.",
									})}
						</AlertDialogDescription>
					</AlertDialogHeader>
					<AlertDialogFooter>
						<AlertDialogCancel disabled={busy}>
							{t({ message: "Cancel" })}
						</AlertDialogCancel>
						<AlertDialogAction
							variant="destructive"
							disabled={busy}
							onClick={(event) => {
								// Stays open until the host has answered.
								event.preventDefault();
								confirmed();
							}}
						>
							{removing ? t({ message: "Remove" }) : t({ message: "Replace" })}
						</AlertDialogAction>
					</AlertDialogFooter>
				</AlertDialogContent>
			</AlertDialog>
		</>
	);
}

function isChanged(skill: AgentSkill) {
	return skill.state === "modified" || skill.state === "own";
}
