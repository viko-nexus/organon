import { Trans, useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import {
	ResizableHandle,
	ResizablePanel,
	ResizablePanelGroup,
} from "@organon/ui/resizable";
import { Tooltip, TooltipContent, TooltipTrigger } from "@organon/ui/tooltip";
import { cn } from "@organon/ui/utils";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import {
	LuKeyRound,
	LuLayoutGrid,
	LuPlus,
	LuRefreshCw,
	LuSettings,
	LuSparkles,
	LuTerminal,
} from "react-icons/lu";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { useServersHealth } from "renderer/routes/_authenticated/_dashboard/stores/serversHealthStore";
import { AddServerDialog } from "renderer/routes/_authenticated/components/AddServerDialog";
import {
	isContainerFailing,
	type ServerContainer,
	type ServerReadResult,
	serverChatCommand,
	sshCopyIdCommand,
	sshTerminalCommand,
} from "shared/servers";
import { ContainerList } from "./components/ContainerList";
import { RingGauge } from "./components/RingGauge";
import { ServerTerminalPanel } from "./components/ServerTerminalPanel";
import { Sparkline } from "./components/Sparkline";
import { WebServerList } from "./components/WebServerList";
import { formatSpace, watchedDisk } from "./utils/diskSpace";
import { formatUptime, readingFacts } from "./utils/readingFacts";
import { readingSummary } from "./utils/readingSummary";
import { type ServerHealth, serverHealth } from "./utils/serverHealth";
import { useServerHistory } from "./utils/serverHistory";
import { serverSpec } from "./utils/serverSpec";
import { stripLabels } from "./utils/stripLabels";

/** Readings are taken only while this page is open (the MVP default). */
const READING_INTERVAL_MS = 60_000;
/** The server on screen is read more often, for its live charts. */
const DETAIL_INTERVAL_MS = 15_000;
/** The terminal's share of the page width, in percent, until it is dragged. */
const TERMINAL_DEFAULT_SIZE = 45;

const HEALTH_DOT: Record<ServerHealth, string> = {
	ok: "bg-green-500",
	warning: "bg-amber-500",
	attention: "bg-amber-500",
	critical: "bg-red-500",
	unknown: "bg-muted-foreground/40",
};

function useServerReading(alias: string, intervalMs = READING_INTERVAL_MS) {
	const query = electronTrpc.servers.read.useQuery(
		{ alias },
		{ refetchInterval: intervalMs, staleTime: intervalMs / 2 },
	);
	const add = useServerHistory((state) => state.add);
	const setHealth = useServersHealth((state) => state.set);
	const data = query.data;
	useEffect(() => {
		setHealth(alias, serverHealth(data));
		if (data?.status !== "ok") return;
		const { reading } = data;
		add(alias, {
			at: data.readAt,
			cpu: reading.cpuPercent,
			memory: reading.memory?.percent ?? null,
			disk: reading.disks.length
				? Math.max(...reading.disks.map((disk) => disk.percent))
				: null,
		});
	}, [alias, data, add, setHealth]);
	return query;
}

/** The address an alias connects to, from the ssh config (no connection). */
function useServerHostName(alias: string): string | null {
	const { data } = electronTrpc.servers.hostName.useQuery(
		{ alias },
		{ staleTime: 5 * 60_000 },
	);
	return data ?? null;
}

function useHistory(alias: string) {
	return useServerHistory((state) => state.byAlias[alias]) ?? [];
}

const HEALTH_PILL: Record<ServerHealth, string> = {
	ok: "bg-emerald-500/15 text-emerald-600 dark:text-emerald-400",
	warning: "bg-amber-500/15 text-amber-600 dark:text-amber-400",
	attention: "bg-amber-500/15 text-amber-600 dark:text-amber-400",
	critical: "bg-red-500/15 text-red-600 dark:text-red-400",
	unknown: "bg-muted text-muted-foreground",
};

function useHealthLabels(): Record<ServerHealth, string> {
	const { t } = useLingui();
	return {
		ok: t({ message: "Healthy" }),
		warning: t({ message: "Warning" }),
		attention: t({ message: "Needs you" }),
		critical: t({ message: "Critical" }),
		unknown: t({ message: "Reading…" }),
	};
}

function useStatusTexts(): Record<
	Exclude<ServerReadResult, { status: "ok" }>["status"],
	string
> {
	const { t } = useLingui();
	return {
		needs_key: t({
			message:
				"No SSH key this server accepts. Organon never asks for a password; add your key to ssh-agent or ~/.ssh/config.",
		}),
		host_key_unknown: t({
			message:
				"This server's host key is not trusted yet. Open its terminal once and accept the key.",
		}),
		host_key_changed: t({
			message:
				"This server's host key changed. That can be a rebuilt server or an attack; check before trusting it.",
		}),
		unreachable: t({ message: "Could not reach this server." }),
		error: t({ message: "The reading failed." }),
	};
}

function HealthPill({ health }: { health: ServerHealth }) {
	const labels = useHealthLabels();
	return (
		<span
			className={cn(
				"rounded-full px-2 py-0.5 text-[10px] font-medium",
				HEALTH_PILL[health],
			)}
		>
			{labels[health]}
		</span>
	);
}

/** Load against the core count: 100% means one waiting task per core. */
function loadPercent(load: number, cores: number | null): number {
	return Math.round((load / Math.max(1, cores ?? 1)) * 100);
}

/** The load as ssh's `uptime` shows it, not capped like the ring. */
function formatLoad(load: number): string {
	return load.toFixed(load >= 10 ? 1 : 2);
}

function formatKb(kb: number): string {
	const gb = kb / 1024 / 1024;
	return gb >= 1 ? `${gb.toFixed(1)} GB` : `${Math.round(kb / 1024)} MB`;
}

/** Servers: a strip of VPSes like Mail's accounts, an All grid, and one server's health. */
export function ServersView({ selected }: { selected: string | null }) {
	const { t } = useLingui();
	const navigate = useNavigate();
	const { data: settings } = electronTrpc.servers.settings.useQuery();
	const { data: hosts } = electronTrpc.servers.list.useQuery();
	const retainHealth = useServersHealth((state) => state.retain);
	const [terminalSize, setTerminalSize] = useState(TERMINAL_DEFAULT_SIZE);
	const [isAddOpen, setIsAddOpen] = useState(false);
	const visible =
		settings?.enabled && hosts
			? hosts.filter((alias) => !settings.hidden.includes(alias))
			: null;
	const visibleKey = visible?.join("\n") ?? null;
	useEffect(() => {
		if (visibleKey !== null) {
			retainHealth(visibleKey ? visibleKey.split("\n") : []);
		}
	}, [visibleKey, retainHealth]);
	if (!settings) return null;
	if (!settings.enabled) {
		return (
			<div className="flex h-full flex-1 items-center justify-center p-6">
				<div className="max-w-sm text-center text-sm text-muted-foreground">
					<Trans>
						Servers is turned off. Turn it on in Settings › Servers.
					</Trans>
					<div className="mt-3">
						<Button
							size="sm"
							onClick={() => navigate({ to: "/settings/servers" })}
						>
							<Trans>Open Settings</Trans>
						</Button>
					</div>
				</div>
			</div>
		);
	}
	const shown = visible ?? [];
	const labels = stripLabels(shown);
	const open = (server: string | null) =>
		navigate({ to: "/servers", search: server ? { server } : {} });

	return (
		<div className="flex h-full min-h-0 min-w-0 flex-1">
			<nav className="flex w-14 shrink-0 flex-col items-center gap-2 overflow-y-auto border-r py-3">
				<StripButton
					label={t({ message: "All servers" })}
					tooltip={<Trans>All servers</Trans>}
					active={selected === null}
					onClick={() => open(null)}
					icon={<LuLayoutGrid className="size-4" />}
				/>
				<div className="h-px w-6 bg-border" />
				{shown.map((alias) => (
					<ServerStripButton
						key={alias}
						alias={alias}
						label={labels[alias] ?? alias}
						active={selected === alias}
						onClick={() => open(alias)}
					/>
				))}
				<StripButton
					label={t({ message: "Add server" })}
					tooltip={<Trans>Add server</Trans>}
					active={false}
					onClick={() => setIsAddOpen(true)}
					icon={<LuPlus className="size-4" />}
				/>
				<div className="flex-1" />
				<StripButton
					label={t({ message: "Servers settings" })}
					tooltip={<Trans>Servers settings</Trans>}
					active={false}
					onClick={() => navigate({ to: "/settings/servers" })}
					icon={<LuSettings className="size-4" strokeWidth={1.5} />}
				/>
			</nav>
			<AddServerDialog
				open={isAddOpen}
				onOpenChange={setIsAddOpen}
				onAdded={(alias) => open(alias)}
			/>
			<main className="min-h-0 min-w-0 flex-1">
				{shown.length === 0 ? (
					<div className="flex flex-col items-start gap-3 p-6 text-sm text-muted-foreground">
						<p>
							<Trans>
								No servers yet. Add one here, or add a Host to ~/.ssh/config.
							</Trans>
						</p>
						<Button
							size="sm"
							className="gap-1.5"
							onClick={() => setIsAddOpen(true)}
						>
							<LuPlus className="size-3.5" />
							<Trans>Add server</Trans>
						</Button>
					</div>
				) : selected && shown.includes(selected) ? (
					<ServerDetail
						key={selected}
						alias={selected}
						terminalSize={terminalSize}
						onTerminalResize={setTerminalSize}
					/>
				) : (
					<div className="h-full overflow-y-auto p-6">
						<div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
							{shown.map((alias) => (
								<ServerCard
									key={alias}
									alias={alias}
									onOpen={() => open(alias)}
								/>
							))}
						</div>
					</div>
				)}
			</main>
		</div>
	);
}

function StripButton({
	label,
	tooltip,
	active,
	onClick,
	icon,
	dot,
}: {
	label: string;
	tooltip: React.ReactNode;
	active: boolean;
	onClick: () => void;
	icon: React.ReactNode;
	dot?: string;
}) {
	return (
		<Tooltip delayDuration={300}>
			<TooltipTrigger asChild>
				<button
					type="button"
					aria-label={label}
					aria-current={active ? "page" : undefined}
					onClick={onClick}
					className={cn(
						"relative flex size-9 items-center justify-center rounded-lg text-xs font-semibold transition-colors",
						active
							? "bg-fill-selected text-foreground"
							: "text-muted-foreground hover:bg-fill-hover",
					)}
				>
					{icon}
					{dot && (
						<span
							aria-hidden
							className={cn(
								"absolute right-0.5 bottom-0.5 size-2 rounded-full ring-2 ring-background",
								dot,
							)}
						/>
					)}
				</button>
			</TooltipTrigger>
			<TooltipContent side="right" className="max-w-64">
				{tooltip}
			</TooltipContent>
		</Tooltip>
	);
}

function ServerStripButton({
	alias,
	label,
	active,
	onClick,
}: {
	alias: string;
	label: string;
	active: boolean;
	onClick: () => void;
}) {
	const { data } = useServerReading(alias);
	const healthLabels = useHealthLabels();
	const statusTexts = useStatusTexts();
	const health = serverHealth(data);
	const detail = !data
		? null
		: data.status === "ok"
			? readingSummary(data.reading)
			: statusTexts[data.status];
	return (
		<StripButton
			label={`${alias}, ${healthLabels[health]}`}
			tooltip={
				<div className="flex flex-col gap-0.5">
					<span className="font-medium">
						{alias} · {healthLabels[health]}
					</span>
					{detail && <span className="opacity-80">{detail}</span>}
				</div>
			}
			active={active}
			onClick={onClick}
			icon={
				<span className="rounded-md bg-muted px-1.5 py-1 text-[10px]">
					{label}
				</span>
			}
			dot={HEALTH_DOT[health]}
		/>
	);
}

function StatusNote({
	result,
}: {
	result: Exclude<ServerReadResult, { status: "ok" }>;
}) {
	const text = useStatusTexts();
	return (
		<div className="rounded-md border border-dashed px-3 py-2 text-xs text-muted-foreground">
			<p>{text[result.status]}</p>
			{result.message && (
				<p className="mt-1 font-mono text-[10px] opacity-70">
					{result.message}
				</p>
			)}
		</div>
	);
}

function Meter({
	label,
	percent,
	note,
	detail,
}: {
	label: string;
	percent: number;
	/** Shown beside the bar, such as the sizes. */
	note?: string;
	detail?: string;
}) {
	return (
		<div
			className={cn(
				"grid items-center gap-2 text-xs",
				note ? "grid-cols-[5rem_1fr_auto_3rem]" : "grid-cols-[5rem_1fr_3rem]",
			)}
		>
			<span className="truncate text-muted-foreground">{label}</span>
			<div className="h-1.5 overflow-hidden rounded-full bg-muted">
				<div
					className={cn(
						"h-full rounded-full",
						percent >= 98
							? "bg-red-500"
							: percent >= 90
								? "bg-amber-500"
								: "bg-foreground/60",
					)}
					style={{ width: `${Math.max(1, Math.min(100, percent))}%` }}
				/>
			</div>
			{note && (
				<span className="whitespace-nowrap text-right tabular-nums text-muted-foreground">
					{note}
				</span>
			)}
			<span className="text-right tabular-nums" title={detail}>
				{percent}%
			</span>
		</div>
	);
}

function ContainerSummary({ items }: { items: ServerContainer[] }) {
	const total = items.length;
	const running = items.filter((item) => item.state === "running").length;
	const failing = items.filter(isContainerFailing).length;
	return (
		<div className="flex items-center gap-2 text-[10px] text-muted-foreground">
			<Trans>
				{running} of {total} containers running
			</Trans>
			{failing > 0 && (
				<span className="text-red-600 dark:text-red-400">
					<Trans>{failing} failing</Trans>
				</span>
			)}
		</div>
	);
}

function ServerCard({ alias, onOpen }: { alias: string; onOpen: () => void }) {
	const { t } = useLingui();
	const { data } = useServerReading(alias);
	const history = useHistory(alias);
	const health = serverHealth(data);
	const reading = data?.status === "ok" ? data.reading : null;
	const hostName = useServerHostName(alias);
	// The card shows the space left on the fullest data disk (D-70).
	const disk = reading ? watchedDisk(reading.disks) : null;
	// The space left, in the words a technician reads on a dashboard.
	const available = t({ message: "Disk free" });
	return (
		<button
			type="button"
			onClick={onOpen}
			className="flex flex-col gap-3 rounded-xl border bg-card/40 p-4 text-left transition-colors hover:bg-fill-hover"
		>
			<div className="flex items-center gap-2">
				<span className={cn("size-2 rounded-full", HEALTH_DOT[health])} />
				<span className="truncate text-sm font-medium">{alias}</span>
				{hostName && hostName !== alias && (
					<span className="truncate font-mono text-[10px] text-muted-foreground">
						{hostName}
					</span>
				)}
				<span className="ml-auto">
					<HealthPill health={health} />
				</span>
			</div>
			{!data ? (
				<p className="text-xs text-muted-foreground">
					<Trans>Reading…</Trans>
				</p>
			) : data.status === "ok" && reading ? (
				<>
					<div className="flex justify-around">
						<RingGauge size={58} label="CPU" percent={reading.cpuPercent} />
						<RingGauge
							size={58}
							label="RAM"
							percent={reading.memory?.percent ?? null}
						/>
						<RingGauge
							size={58}
							label={
								!disk || disk.mount === "/"
									? available
									: `${available} ${disk.mount}`
							}
							percent={disk?.percent ?? null}
							text={disk ? formatSpace(disk.availableKb) : undefined}
							detail={
								disk
									? `${disk.mount}: ${formatSpace(disk.availableKb)} / ${formatSpace(disk.sizeKb)}`
									: undefined
							}
						/>
					</div>
					<Sparkline label="CPU" values={history.map((point) => point.cpu)} />
					{serverSpec(reading) && (
						<div className="text-[10px] tabular-nums text-muted-foreground">
							{serverSpec(reading)}
						</div>
					)}
					{reading.containers?.state === "ok" &&
						reading.containers.items.length > 0 && (
							<ContainerSummary items={reading.containers.items} />
						)}
					<div className="flex justify-between gap-2 text-[10px] text-muted-foreground">
						<span className="truncate">{reading.os ?? reading.hostname}</span>
						{reading.uptimeSeconds !== null && (
							<span className="shrink-0">
								<Trans>Up</Trans> {formatUptime(reading.uptimeSeconds)}
							</span>
						)}
					</div>
				</>
			) : (
				data.status !== "ok" && <StatusNote result={data} />
			)}
		</button>
	);
}

function ServerDetail({
	alias,
	terminalSize,
	onTerminalResize,
}: {
	alias: string;
	terminalSize: number;
	onTerminalResize: (size: number) => void;
}) {
	const { t } = useLingui();
	const { data, refetch, isFetching } = useServerReading(
		alias,
		DETAIL_INTERVAL_MS,
	);
	const history = useHistory(alias);
	const [terminal, setTerminal] = useState<"ssh" | "install-key" | null>(null);
	const { data: managed } = electronTrpc.servers.managed.useQuery();
	const identityFile =
		managed?.find((host) => host.alias === alias)?.identityFile ?? null;
	const terminalOpen = terminal === "ssh";
	const terminalCommand = sshTerminalCommand(alias);
	const installKeyCommand = sshCopyIdCommand(alias, identityFile);
	const panelCommand =
		terminal === "ssh"
			? terminalCommand
			: terminal === "install-key"
				? installKeyCommand
				: null;
	const reading = data?.status === "ok" ? data.reading : null;
	const detailDisk = reading ? watchedDisk(reading.disks) : null;
	const health = serverHealth(data);
	const statusTexts = useStatusTexts();
	const hostName = useServerHostName(alias);
	const { data: chatFolder } = electronTrpc.servers.chatFolder.useQuery(
		undefined,
		{ staleTime: Number.POSITIVE_INFINITY },
	);
	// The prompt is taken when the chat opens; null closes it.
	const [chatPrompt, setChatPrompt] = useState<string | null>(null);
	const chatCommand = chatPrompt ? serverChatCommand(chatPrompt) : null;
	const shellCommand = terminal ? panelCommand : null;
	const askAi = () => {
		if (chatPrompt !== null) {
			setChatPrompt(null);
			return;
		}
		const facts = !data
			? t({ message: "not read yet" })
			: data.status === "ok"
				? readingFacts(data.reading)
				: [statusTexts[data.status], data.message].filter(Boolean).join(" ");
		const text = t({
			message: `Look at the server ${alias} over SSH (ssh ${alias}). Organon's last reading: ${facts}. Find the cause of any problem with read-only commands first, and ask me before you change anything on the server.`,
		});
		setChatPrompt(text);
	};
	return (
		<ResizablePanelGroup direction="horizontal">
			<ResizablePanel id="server-detail" order={1} minSize={30}>
				<div className="h-full overflow-y-auto p-6">
					<div className="flex max-w-4xl flex-col gap-4">
						<div className="flex flex-wrap items-center gap-2">
							<span
								className={cn("size-2.5 rounded-full", HEALTH_DOT[health])}
							/>
							<h2 className="text-lg font-semibold">{alias}</h2>
							{hostName && hostName !== alias && (
								<span className="font-mono text-xs text-muted-foreground">
									{hostName}
								</span>
							)}
							<HealthPill health={health} />
							{reading?.hostname && (
								<span className="text-xs text-muted-foreground">
									{reading.hostname}
									{reading.os ? ` · ${reading.os}` : ""}
								</span>
							)}
							{reading && serverSpec(reading) && (
								<span className="rounded bg-muted px-1.5 py-0.5 text-[11px] tabular-nums text-muted-foreground">
									{serverSpec(reading)}
								</span>
							)}
							<div className="ml-auto flex items-center gap-1">
								<Button
									size="sm"
									variant={terminalOpen ? "secondary" : "outline"}
									className="gap-1.5"
									disabled={!terminalCommand}
									aria-pressed={terminalOpen}
									onClick={() => setTerminal(terminalOpen ? null : "ssh")}
								>
									<LuTerminal className="size-3.5" />
									{terminalOpen ? (
										<Trans>Close terminal</Trans>
									) : (
										<Trans>Open terminal</Trans>
									)}
								</Button>
								<Button
									size="sm"
									variant={chatPrompt !== null ? "secondary" : "outline"}
									className="gap-1.5"
									disabled={!chatFolder}
									aria-pressed={chatPrompt !== null}
									onClick={askAi}
								>
									<LuSparkles className="size-3.5" />
									{chatPrompt !== null ? (
										<Trans>Close AI</Trans>
									) : (
										<Trans>Ask AI</Trans>
									)}
								</Button>
								<Button
									size="icon"
									variant="ghost"
									className="size-8"
									aria-label={t({ message: "Refresh" })}
									disabled={isFetching}
									onClick={() => void refetch()}
								>
									<LuRefreshCw
										className={cn("size-3.5", isFetching && "animate-spin")}
									/>
								</Button>
							</div>
						</div>
						{!data ? (
							<p className="text-sm text-muted-foreground">
								<Trans>Reading…</Trans>
							</p>
						) : data.status !== "ok" ? (
							<>
								<StatusNote result={data} />
								{(data.status === "needs_key" ||
									data.status === "host_key_unknown") &&
									installKeyCommand && (
										<div className="flex flex-col items-start gap-2 rounded-xl border bg-card/40 p-4 text-xs text-muted-foreground">
											<p>
												<Trans>
													Install your public key on this server once.
													ssh-copy-id asks for the server's password in the
													terminal; Organon does not keep it.
												</Trans>
											</p>
											<Button
												size="sm"
												className="gap-1.5"
												onClick={() => setTerminal("install-key")}
											>
												<LuKeyRound className="size-3.5" />
												<Trans>Install key</Trans>
											</Button>
										</div>
									)}
							</>
						) : (
							reading && (
								<>
									<div className="flex flex-wrap justify-around gap-4 rounded-xl border bg-card/40 p-4">
										<RingGauge
											size={96}
											label={`CPU${reading.cpuCount ? ` · ${reading.cpuCount}` : ""}`}
											percent={reading.cpuPercent}
										/>
										<RingGauge
											size={96}
											label="RAM"
											percent={reading.memory?.percent ?? null}
											detail={
												reading.memory
													? `${formatKb(reading.memory.usedKb)} / ${formatKb(reading.memory.totalKb)}`
													: undefined
											}
										/>
										{detailDisk && (
											<RingGauge
												size={96}
												label={
													detailDisk.mount === "/"
														? t({ message: "Disk free" })
														: `${t({ message: "Disk free" })} ${detailDisk.mount}`
												}
												percent={detailDisk.percent}
												text={formatSpace(detailDisk.availableKb)}
												detail={`${formatSpace(detailDisk.usedKb)} / ${formatSpace(detailDisk.sizeKb)}`}
											/>
										)}
										{reading.swap && (
											<RingGauge
												size={96}
												label="Swap"
												percent={reading.swap.percent}
												detail={`${formatKb(reading.swap.usedKb)} / ${formatKb(reading.swap.totalKb)}`}
											/>
										)}
										{reading.load && (
											<RingGauge
												size={96}
												label={`${t({ message: "Load (15 min)" })}${reading.cpuCount ? ` · ${reading.cpuCount} CPU` : ""}`}
												percent={loadPercent(reading.load[2], reading.cpuCount)}
												text={formatLoad(reading.load[2])}
												detail={`${reading.load.map((n) => n.toFixed(2)).join(" · ")} / ${reading.cpuCount ?? "?"} CPU`}
											/>
										)}
									</div>
									<div className="grid gap-4 rounded-xl border bg-card/40 p-4 sm:grid-cols-3">
										<Sparkline
											label="CPU"
											values={history.map((point) => point.cpu)}
										/>
										<Sparkline
											label="RAM"
											values={history.map((point) => point.memory)}
										/>
										<Sparkline
											label={t({ message: "Disk used" })}
											values={history.map((point) => point.disk)}
										/>
									</div>
									<div className="flex flex-col gap-2 rounded-xl border bg-card/40 p-4">
										{reading.disks.map((disk) => (
											<Meter
												key={disk.mount}
												label={disk.mount}
												percent={disk.percent}
												note={`${formatSpace(disk.usedKb)} / ${formatSpace(disk.sizeKb)} · ${t({ message: "Disk free" })} ${formatSpace(disk.availableKb)}`}
												detail={disk.type}
											/>
										))}
										<div className="mt-1 flex flex-wrap gap-x-6 gap-y-1 text-xs text-muted-foreground">
											{reading.load && (
												<span>
													<Trans>Load</Trans>{" "}
													{reading.load.map((n) => n.toFixed(2)).join(" · ")}
												</span>
											)}
											{reading.uptimeSeconds !== null && (
												<span>
													<Trans>Up</Trans>{" "}
													{formatUptime(reading.uptimeSeconds)}
												</span>
											)}
										</div>
									</div>
									<WebServerList reading={reading} />
									{reading.containers && (
										<ContainerList containers={reading.containers} />
									)}
									<p className="text-[10px] text-muted-foreground">
										<Trans>
											Charts cover this session, while the page is open.
										</Trans>
									</p>
								</>
							)
						)}
					</div>
				</div>
			</ResizablePanel>
			{(shellCommand || chatCommand) && (
				<>
					<ResizableHandle withHandle />
					<ResizablePanel
						id="server-side"
						order={2}
						defaultSize={terminalSize}
						minSize={25}
						maxSize={70}
						onResize={onTerminalResize}
					>
						<ResizablePanelGroup direction="vertical">
							{shellCommand && (
								<ResizablePanel id="server-shell" order={1} minSize={20}>
									<ServerTerminalPanel
										key={terminal}
										command={shellCommand}
										onClose={() => setTerminal(null)}
										onEnded={(code) => {
											if (terminal === "install-key" && code === 0) {
												void refetch();
											}
										}}
									/>
								</ResizablePanel>
							)}
							{shellCommand && chatCommand && <ResizableHandle withHandle />}
							{chatCommand && (
								<ResizablePanel id="server-chat" order={2} minSize={20}>
									<ServerTerminalPanel
										command={chatCommand}
										title={`Claude Code · ${alias}`}
										icon={<LuSparkles className="size-3.5 shrink-0" />}
										cwd={chatFolder}
										onClose={() => setChatPrompt(null)}
									/>
								</ResizablePanel>
							)}
						</ResizablePanelGroup>
					</ResizablePanel>
				</>
			)}
		</ResizablePanelGroup>
	);
}
