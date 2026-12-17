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
import { LuArrowLeft, LuFolderPlus, LuPlus, LuX } from "react-icons/lu";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { type AgentSkill, useAgentSkills } from "../../hooks/useAgentSkills";
import {
	type SkillRevision,
	useSkillLibrary,
} from "../../hooks/useSkillLibrary";
import { LibrarySkillDetail } from "./components/LibrarySkillDetail";
import { type SkillDraft, SkillForm } from "./components/SkillForm";
import { SkillLibrary } from "./components/SkillLibrary";

type Confirm =
	| { kind: "remove"; skill: AgentSkill }
	| { kind: "replace"; path: string }
	| { kind: "delete"; slug: string }
	| { kind: "newer"; skill: SkillDraft };

type Page =
	| { name: "lists" }
	| { name: "form"; latest: SkillRevision | null }
	| { name: "skill"; slug: string };

const LISTS: Page = { name: "lists" };

/** The host's rule for a skill's name; a folder named otherwise is only listed. */
const NAME = /^[a-z0-9]+(-[a-z0-9]+)*$/;

const isCode = (error: unknown, code: string) =>
	error instanceof TRPCClientError && error.data?.code === code;

/** The host's answer when a skill changed by hand would be lost. */
const needsYes = (error: unknown) => isCode(error, "PRECONDITION_FAILED");

/** OpenBot's skills dialog: what an agent has, each with a switch, and the library it gets them from. */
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
	const library = useSkillLibrary(hostUrl);
	const [tab, setTab] = useState("all");
	const [page, setPage] = useState(LISTS);
	const onlyEnabled = tab === "enabled";
	const [confirm, setConfirm] = useState<Confirm | null>(null);
	const busy =
		selectDirectory.isPending ||
		install.isPending ||
		setEnabled.isPending ||
		remove.isPending ||
		library.write.isPending ||
		library.remove.isPending;
	const skills = list.data?.skills ?? [];
	const has = (slug: string) => skills.find((skill) => skill.slug === slug);
	const shown = skills.filter((skill) => skill.enabled || !onlyEnabled);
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
	const give = ({ slug, path }: { slug: string; path: string }) => {
		const now = has(slug);
		// The host asks only about changes by hand; this one the library cannot bring back either.
		if (now && now.state !== "own" && now.revision === null)
			setConfirm({ kind: "replace", path });
		else add(path, false);
	};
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
	const save = (skill: SkillDraft) =>
		library.write.mutate(skill, {
			onSuccess: (saved) => {
				setConfirm(null);
				setTab("library");
				setPage({ name: "skill", slug: saved.slug });
				// A new version reaches only an agent that has the skill.
				if (!skill.expectedRevision || has(saved.slug)) give(saved);
			},
			onError: async (error) => {
				if (!skill.expectedRevision || !isCode(error, "CONFLICT"))
					return fail(error);
				try {
					const { revision } = await library.latest(skill.slug);
					setConfirm({
						kind: "newer",
						skill: { ...skill, expectedRevision: revision },
					});
				} catch (error) {
					fail(error);
				}
			},
		});
	const confirmed = () => {
		if (confirm?.kind === "newer") save(confirm.skill);
		if (confirm?.kind === "replace") add(confirm.path, true);
		if (confirm?.kind === "delete")
			library.remove.mutate(
				{ slug: confirm.slug },
				{
					onSuccess: () => setPage(LISTS),
					onSettled: () => setConfirm(null),
					onError: fail,
				},
			);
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
	const asks = () => {
		if (confirm?.kind === "remove")
			return {
				title: t({ message: `Remove skill ${confirm.skill.slug}?` }),
				text: isChanged(confirm.skill)
					? t({
							message:
								"It was changed by hand or not installed by Organon. Its files are deleted and cannot be brought back.",
						})
					: t({ message: "Its files are deleted from this agent." }),
				action: t({ message: "Remove" }),
			};
		if (confirm?.kind === "delete")
			return {
				title: t({ message: `Delete ${confirm.slug} from the library?` }),
				text: t({
					message:
						"All its versions are deleted. Agents that have the skill keep their copy.",
				}),
				action: t({ message: "Delete" }),
			};
		if (confirm?.kind === "newer")
			return {
				title: t({ message: "Save over a newer version?" }),
				text: t({
					message: `Version ${confirm.skill.expectedRevision} was saved while you were editing. It stays in the history, and yours becomes the latest.`,
				}),
				action: t({ message: "Save new version" }),
			};
		return {
			title: t({ message: "Replace the skill this agent has?" }),
			text: t({
				message:
					"It was changed by hand or does not come from the library. Its files are lost.",
			}),
			action: t({ message: "Replace" }),
		};
	};
	const ask = asks();
	const title = () => {
		if (page.name === "skill") return page.slug;
		if (page.name === "lists") return t({ message: `Skills of ${agentName}` });
		return page.latest
			? t({ message: `Edit ${page.latest.slug}` })
			: t({ message: "Create skill" });
	};
	const keepForm = (event: Event) => {
		// Escape or a click outside would lose what was typed.
		if (page.name === "form") event.preventDefault();
	};

	return (
		<>
			<Dialog
				modal
				open={open}
				onOpenChange={(next) => {
					// A click or Escape in the confirmation reaches this dialog too.
					if (!next && (busy || confirm)) return;
					if (!next) setPage(LISTS);
					onOpenChange(next);
				}}
			>
				<DialogContent
					className="max-h-[85vh] overflow-y-auto sm:max-w-[600px]"
					onEscapeKeyDown={keepForm}
					onInteractOutside={keepForm}
				>
					<DialogHeader>
						<div className="flex items-center gap-2">
							{page.name === "skill" && (
								<Button
									variant="ghost"
									size="icon"
									className="size-7"
									aria-label={t({ message: "Back to the library" })}
									onClick={() => setPage(LISTS)}
								>
									<LuArrowLeft className="size-4" />
								</Button>
							)}
							<DialogTitle>{title()}</DialogTitle>
						</div>
						<DialogDescription>
							{page.name === "lists"
								? t({
										message:
											"A skill is a folder with a SKILL.md file. Adding one with the same name updates it.",
									})
								: t({
										message:
											"The library keeps every version. An agent has a copy of one of them.",
									})}
						</DialogDescription>
					</DialogHeader>
					{page.name === "form" && (
						<SkillForm
							latest={page.latest}
							saving={busy}
							onCancel={() =>
								setPage(
									page.latest
										? { name: "skill", slug: page.latest.slug }
										: LISTS,
								)
							}
							onSave={save}
						/>
					)}
					{page.name === "skill" && (
						<LibrarySkillDetail
							hostUrl={hostUrl}
							slug={page.slug}
							has={has(page.slug)}
							disabled={busy || !list.data}
							onGive={give}
							onEdit={(latest) => setPage({ name: "form", latest })}
							onDelete={() => setConfirm({ kind: "delete", slug: page.slug })}
						/>
					)}
					{page.name === "lists" && (
						<>
							<div className="flex items-center justify-between gap-4">
								<Tabs value={tab} onValueChange={setTab}>
									<TabsList>
										<TabsTrigger value="all">
											{t({ message: "All" })}
										</TabsTrigger>
										<TabsTrigger value="enabled">
											{t({ message: "Enabled" })}
										</TabsTrigger>
										<TabsTrigger value="library">
											{t({ message: "Library" })}
										</TabsTrigger>
									</TabsList>
								</Tabs>
								<div className="flex gap-2">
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
									<Button
										size="sm"
										className="gap-1.5"
										disabled={busy || !list.data}
										onClick={() => setPage({ name: "form", latest: null })}
									>
										<LuPlus className="size-3.5" />
										{t({ message: "Create skill" })}
									</Button>
								</div>
							</div>
							{full && (
								<p className="text-sm text-muted-foreground">
									{t({
										message: `This agent has all ${limit} skills it can have. Remove one to add another.`,
									})}
								</p>
							)}
							{tab === "library" ? (
								<SkillLibrary
									hostUrl={hostUrl}
									agentSkills={skills}
									disabled={busy || !list.data}
									onOpen={(slug) => setPage({ name: "skill", slug })}
									onGive={give}
								/>
							) : list.isError ? (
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
													{skill.revision !== null && (
														<span className="text-xs tabular-nums text-muted-foreground">
															{t({ message: `v${skill.revision}` })}
														</span>
													)}
													{states[skill.state] && (
														<Badge variant="outline">
															{states[skill.state]}
														</Badge>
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
															(skill.state === "needs-repair" &&
																!skill.description)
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
														onClick={() =>
															setConfirm({ kind: "remove", skill })
														}
													>
														<LuX className="size-3.5" />
													</Button>
												</>
											)}
										</li>
									))}
								</ul>
							)}
						</>
					)}
				</DialogContent>
			</Dialog>
			<AlertDialog
				open={confirm !== null}
				onOpenChange={(next) => !next && !busy && setConfirm(null)}
			>
				<AlertDialogContent>
					<AlertDialogHeader>
						<AlertDialogTitle>{ask.title}</AlertDialogTitle>
						<AlertDialogDescription>{ask.text}</AlertDialogDescription>
					</AlertDialogHeader>
					<AlertDialogFooter>
						<AlertDialogCancel disabled={busy}>
							{t({ message: "Cancel" })}
						</AlertDialogCancel>
						<AlertDialogAction
							variant={confirm?.kind === "newer" ? "default" : "destructive"}
							disabled={busy}
							onClick={(event) => {
								// Stays open until the host has answered.
								event.preventDefault();
								confirmed();
							}}
						>
							{ask.action}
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
