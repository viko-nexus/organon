import { Trans, useLingui } from "@lingui/react/macro";
import { Input } from "@organon/ui/input";
import { cn } from "@organon/ui/utils";
import { useState } from "react";
import type { ServerContainer, ServerContainers } from "shared/servers";
import { filterContainers } from "../../utils/filterContainers";

const FIRST_ROWS = 12;

function isFailing(item: ServerContainer): boolean {
	return item.health === "unhealthy" || item.state === "restarting";
}

function rank(item: ServerContainer): number {
	if (isFailing(item)) return 0;
	if (item.health === "starting") return 1;
	if (item.state === "running") return 2;
	return 3;
}

function dot(item: ServerContainer): string {
	if (item.health === "unhealthy") return "bg-red-500";
	if (item.state === "restarting" || item.health === "starting") {
		return "bg-amber-500";
	}
	if (item.state === "running") return "bg-green-500";
	return "bg-muted-foreground/40";
}

/** The server's Docker containers, failing ones first. */
export function ContainerList({
	containers,
}: {
	containers: ServerContainers;
}) {
	const { t } = useLingui();
	const [showAll, setShowAll] = useState(false);
	const [query, setQuery] = useState("");
	if (containers.state === "absent") return null;
	if (containers.state !== "ok") {
		const message = containers.message;
		return (
			<div className="rounded-xl border bg-card/40 p-4 text-xs text-muted-foreground">
				<h3 className="mb-1 text-sm font-medium text-foreground">
					<Trans>Containers</Trans>
				</h3>
				{containers.state === "denied" ? (
					<Trans>
						This SSH user cannot read Docker. Adding it to the docker group
						gives it root-level access on the server, so that is your choice.
					</Trans>
				) : (
					<Trans>Docker did not answer: {message}</Trans>
				)}
			</div>
		);
	}
	const items = [...containers.items].sort(
		(a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name),
	);
	const total = items.length;
	const running = items.filter((item) => item.state === "running").length;
	const failing = items.filter(isFailing).length;
	const matches = filterContainers(items, query);
	const searching = query.trim().length > 0;
	const shown = showAll || searching ? matches : matches.slice(0, FIRST_ROWS);
	return (
		<div className="flex flex-col gap-2 rounded-xl border bg-card/40 p-4">
			<div className="flex items-baseline gap-2">
				<h3 className="text-sm font-medium">
					<Trans>Containers</Trans>
				</h3>
				<span className="text-xs text-muted-foreground">
					<Trans>
						{running} of {total} running
					</Trans>
					{failing > 0 && (
						<span className="ml-2 text-red-600 dark:text-red-400">
							<Trans>{failing} failing</Trans>
						</span>
					)}
				</span>
			</div>
			{total > 0 && (
				<Input
					value={query}
					onChange={(event) => setQuery(event.target.value)}
					placeholder={t({ message: "Search containers by name or image" })}
					aria-label={t({ message: "Search containers" })}
					className="h-8 text-xs"
					spellCheck={false}
				/>
			)}
			{total === 0 ? (
				<p className="text-xs text-muted-foreground">
					<Trans>Docker is installed, with no containers.</Trans>
				</p>
			) : matches.length === 0 ? (
				<p className="text-xs text-muted-foreground">
					<Trans>No container matches.</Trans>
				</p>
			) : (
				<div className="flex flex-col divide-y">
					{shown.map((item) => (
						<div
							key={item.name}
							className="grid grid-cols-[auto_minmax(0,1fr)_minmax(0,1fr)_auto] items-center gap-3 py-1.5 text-xs"
						>
							<span className={cn("size-2 rounded-full", dot(item))} />
							<span className="truncate font-mono" title={item.name}>
								{item.name}
							</span>
							<span
								className="truncate text-muted-foreground"
								title={item.image}
							>
								{item.image}
							</span>
							<span
								className={cn(
									"text-right tabular-nums",
									isFailing(item)
										? "text-red-600 dark:text-red-400"
										: "text-muted-foreground",
								)}
							>
								{item.status}
							</span>
						</div>
					))}
				</div>
			)}
			{!searching && total > FIRST_ROWS && (
				<button
					type="button"
					className="self-start text-xs text-muted-foreground hover:text-foreground"
					onClick={() => setShowAll((current) => !current)}
				>
					{showAll ? (
						<Trans>Show fewer</Trans>
					) : (
						<Trans>Show all {total}</Trans>
					)}
				</button>
			)}
		</div>
	);
}
