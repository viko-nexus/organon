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
import { Button } from "@organon/ui/button";
import { toast } from "@organon/ui/sonner";
import { cn } from "@organon/ui/utils";
import { useState } from "react";
import { LuPlus } from "react-icons/lu";
import { AgentAvatar } from "renderer/routes/_authenticated/components/AgentAvatar";
import { AgentPanel } from "renderer/routes/_authenticated/components/AgentPanel";
import {
	type AgentProfile,
	useAgentProfiles,
} from "renderer/routes/_authenticated/hooks/useAgentProfiles";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { DEFAULT_AGENT_ID } from "renderer/routes/_authenticated/utils/agentBackupOrder";

/** Settings › Agents (D-93): the agents on the left, the selected one's settings on the right. */
export function AgentProfilesSettings() {
	const { t } = useLingui();
	const { activeHostUrl } = useLocalHostService();
	const { list, create, update, remove } = useAgentProfiles(activeHostUrl);
	const agents = list.data?.agents ?? [];
	const [selectedId, setSelectedId] = useState<string | null>(null);
	const [deleting, setDeleting] = useState<AgentProfile | null>(null);
	// Bumped when a save fails, so the panel's fields show the stored values again.
	const [panelReset, setPanelReset] = useState(0);
	const broken = list.data?.broken ?? [];
	const selected =
		agents.find((agent) => agent.id === selectedId) ?? agents[0] ?? null;
	const fail = (error: unknown) => toast.error(errorMessage(error));

	return (
		<div className="mx-auto flex w-full max-w-5xl flex-col gap-4 px-6 py-6">
			<div className="flex items-center justify-between">
				<h2 className="text-xl font-semibold">{t({ message: "Agents" })}</h2>
				<Button
					size="sm"
					variant="outline"
					className="gap-1"
					disabled={!activeHostUrl || create.isPending}
					onClick={() =>
						create.mutate(t({ message: "New agent" }), {
							onSuccess: (agent) => setSelectedId(agent.id),
							onError: fail,
						})
					}
				>
					<LuPlus className="size-3.5" />
					{t({ message: "New agent" })}
				</Button>
			</div>
			{list.isError && (
				<p role="alert" className="text-sm text-destructive">
					{t({ message: "Agents could not be loaded." })}
				</p>
			)}
			{broken.length > 0 && (
				<p role="alert" className="text-sm text-destructive">
					{t({
						message: `These agents could not be read and are not shown: ${broken.join(", ")}`,
					})}
				</p>
			)}
			<div className="grid grid-cols-[220px_1fr] gap-6">
				<ul className="flex flex-col gap-0.5">
					{agents.map((agent) => (
						<li key={agent.id}>
							<button
								type="button"
								aria-current={agent.id === selected?.id ? "true" : undefined}
								onClick={() => setSelectedId(agent.id)}
								className={cn(
									"flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-fill-hover",
									agent.id === selected?.id && "bg-fill-hover",
								)}
							>
								<AgentAvatar
									id={agent.id}
									name={agent.name}
									className="size-6 text-xs"
								/>
								<span className="min-w-0">
									<span className="block truncate font-medium">
										{agent.name}
									</span>
									{agent.title && (
										<span className="block truncate text-xs text-muted-foreground">
											{agent.title}
										</span>
									)}
								</span>
							</button>
						</li>
					))}
				</ul>
				{selected && (
					<AgentPanel
						key={selected.id}
						reset={panelReset}
						agent={selected}
						hostUrl={activeHostUrl}
						onSaveLong={(patch) =>
							update.mutateAsync({ id: selected.id, ...patch })
						}
						onSave={(patch) =>
							update.mutate(
								{ id: selected.id, ...patch },
								{
									onError: (error) => {
										setPanelReset((n) => n + 1);
										fail(error);
									},
								},
							)
						}
						onDelete={
							selected.id === DEFAULT_AGENT_ID
								? undefined
								: () => setDeleting(selected)
						}
					/>
				)}
			</div>
			<AlertDialog
				open={deleting !== null}
				onOpenChange={(open) => !open && setDeleting(null)}
			>
				<AlertDialogContent>
					<AlertDialogHeader>
						<AlertDialogTitle>
							{t({ message: `Delete ${deleting?.name ?? ""}?` })}
						</AlertDialogTitle>
						<AlertDialogDescription>
							{t({
								message:
									"Its settings and skills are removed, except skills changed by hand or not installed by Organon. Chats it already ran stay as they are.",
							})}
						</AlertDialogDescription>
					</AlertDialogHeader>
					<AlertDialogFooter>
						<AlertDialogCancel>{t({ message: "Cancel" })}</AlertDialogCancel>
						<AlertDialogAction
							variant="destructive"
							disabled={remove.isPending}
							onClick={() => {
								if (!deleting) return;
								remove.mutate(deleting.id, {
									onSuccess: () => {
										setDeleting(null);
										setSelectedId(null);
									},
									onError: fail,
								});
							}}
						>
							{t({ message: "Delete" })}
						</AlertDialogAction>
					</AlertDialogFooter>
				</AlertDialogContent>
			</AlertDialog>
		</div>
	);
}
