import { Trans, useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { toast } from "@organon/ui/sonner";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";

type Scope = { kind: "global" } | { kind: "project"; projectId: string };

/** What the automatic memory review saved, and the changes waiting for the owner (D-89, D-90). */
export function MemorySettings() {
	const { t } = useLingui();
	const { activeHostUrl } = useLocalHostService();
	const queryClient = useQueryClient();
	const queryKey = ["host-memory", activeHostUrl] as const;
	const client = activeHostUrl
		? getHostServiceClientByUrl(activeHostUrl)
		: null;
	const memory = useQuery({
		queryKey,
		enabled: !!client,
		queryFn: () => {
			if (!client) throw new Error("Host service unavailable");
			return client.memory.list.query();
		},
	});
	const options = {
		onError: () => toast.error(t({ message: "Couldn't change the memory" })),
		onSettled: () => void queryClient.invalidateQueries({ queryKey }),
	};
	const remove = useMutation({
		mutationFn: (input: { scope: Scope; entry: string }) => {
			if (!client) throw new Error("Host service unavailable");
			return client.memory.remove.mutate(input);
		},
		...options,
	});
	const approve = useMutation({
		mutationFn: (id: string) => {
			if (!client) throw new Error("Host service unavailable");
			return client.memory.approve.mutate({ id });
		},
		...options,
	});
	const reject = useMutation({
		mutationFn: (id: string) => {
			if (!client) throw new Error("Host service unavailable");
			return client.memory.reject.mutate({ id });
		},
		...options,
	});
	const busy =
		!client || remove.isPending || approve.isPending || reject.isPending;

	const entryList = (scope: Scope, entries: string[]) => (
		<ul className="space-y-2">
			{entries.map((entry) => (
				<li
					key={entry}
					className="flex items-start justify-between gap-4 rounded-md border px-3 py-2"
				>
					<span className="text-sm whitespace-pre-wrap">{entry}</span>
					<Button
						size="sm"
						variant="ghost"
						disabled={busy}
						onClick={() => remove.mutate({ scope, entry })}
					>
						<Trans>Remove</Trans>
					</Button>
				</li>
			))}
		</ul>
	);

	const data = memory.data;
	return (
		<div className="p-6 max-w-4xl w-full space-y-8">
			<div>
				<h2 className="text-xl font-semibold">
					<Trans>Memory</Trans>
				</h2>
				<p className="text-sm text-muted-foreground mt-1">
					<Trans>
						After every 10 messages you send in a chat, Organon asks that chat's
						agent, on its small model, what is worth remembering. New facts are
						saved at once and given to agents when a chat starts. Changes and
						removals of saved facts wait here for your approval.
					</Trans>
				</p>
			</div>

			{data && data.pending.length > 0 && (
				<section className="space-y-2">
					<h3 className="text-sm font-medium">
						<Trans>Waiting for your approval</Trans>
					</h3>
					<ul className="space-y-2">
						{data.pending.map((change) => (
							<li
								key={change.id}
								className="rounded-md border px-3 py-2 space-y-1"
							>
								<p className="text-xs text-muted-foreground">
									{change.action === "remove"
										? t({ message: "Remove" })
										: change.action === "add"
											? t({ message: "Add" })
											: t({ message: "Change" })}{" "}
									·{" "}
									{change.scope.kind === "global"
										? t({ message: "Global" })
										: (change.projectName ?? t({ message: "Project" }))}
								</p>
								{change.oldText && (
									<p className="text-sm line-through text-muted-foreground whitespace-pre-wrap">
										{change.oldText}
									</p>
								)}
								{change.newText && (
									<p className="text-sm whitespace-pre-wrap">
										{change.newText}
									</p>
								)}
								{change.reason && (
									<p className="text-xs text-muted-foreground">
										{change.reason}
									</p>
								)}
								<div className="flex justify-end gap-2">
									<Button
										size="sm"
										variant="ghost"
										disabled={busy}
										onClick={() => reject.mutate(change.id)}
									>
										<Trans>Reject</Trans>
									</Button>
									<Button
										size="sm"
										disabled={busy}
										onClick={() => approve.mutate(change.id)}
									>
										<Trans>Approve</Trans>
									</Button>
								</div>
							</li>
						))}
					</ul>
				</section>
			)}

			<section className="space-y-2">
				<h3 className="text-sm font-medium">
					<Trans>Global</Trans>
				</h3>
				{data && data.global.length > 0 ? (
					entryList({ kind: "global" }, data.global)
				) : (
					<p className="text-sm text-muted-foreground">
						<Trans>Nothing saved yet.</Trans>
					</p>
				)}
			</section>

			{data?.projects.map((project) => (
				<section key={project.projectId} className="space-y-2">
					<h3 className="text-sm font-medium">{project.name}</h3>
					{entryList(
						{ kind: "project", projectId: project.projectId },
						project.entries,
					)}
				</section>
			))}
		</div>
	);
}
