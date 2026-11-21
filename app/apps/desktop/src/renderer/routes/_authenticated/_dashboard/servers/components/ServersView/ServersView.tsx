import { Trans, useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { cn } from "@organon/ui/utils";
import { useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";
import { LuLayoutGrid, LuRefreshCw, LuTerminal } from "react-icons/lu";
import { electronTrpc } from "renderer/lib/electron-trpc";
import type { ServerReadResult } from "shared/servers";
import { RingGauge } from "./components/RingGauge";
import { Sparkline } from "./components/Sparkline";
import { type ServerHealth, serverHealth } from "./utils/serverHealth";
import { useServerHistory } from "./utils/serverHistory";

/** Readings are taken only while this page is open (the MVP default). */
const READING_INTERVAL_MS = 60_000;
/** The server on screen is read more often, for its live charts. */
const DETAIL_INTERVAL_MS = 15_000;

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
	const data = query.data;
	useEffect(() => {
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
	}, [alias, data, add]);
	return query;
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

function HealthPill({ health }: { health: ServerHealth }) {
	const { t } = useLingui();
	const label: Record<ServerHealth, string> = {
		ok: t({ message: "Healthy" }),
		warning: t({ message: "Warning" }),
		attention: t({ message: "Needs you" }),
		critical: t({ message: "Critical" }),
		unknown: t({ message: "Reading…" }),
	};
	return (
		<span
			className={cn(
				"rounded-full px-2 py-0.5 text-[10px] font-medium",
				HEALTH_PILL[health],
			)}
		>
			{label[health]}
		</span>
	);
}

/** Load against the core count: 100% means one waiting task per core. */
function loadPercent(load: number, cores: number | null): number {
	return Math.round((load / Math.max(1, cores ?? 1)) * 100);
}

function initials(alias: string): string {
	const parts = alias.split(/[-_.]/).filter(Boolean);
	return (
		(parts[0]?.[0] ?? "") + (parts[1]?.[0] ?? parts[0]?.[1] ?? "")
	).toUpperCase();
}

function formatKb(kb: number): string {
	const gb = kb / 1024 / 1024;
	return gb >= 1 ? `${gb.toFixed(1)} GB` : `${Math.round(kb / 1024)} MB`;
}

function formatUptime(seconds: number): string {
	const days = Math.floor(seconds / 86_400);
	const hours = Math.floor((seconds % 86_400) / 3_600);
	return days > 0 ? `${days} d ${hours} h` : `${hours} h`;
}

/** Servers: a strip of VPSes like Mail's accounts, an All grid, and one server's health. */
export function ServersView({ selected }: { selected: string | null }) {
	const { t } = useLingui();
	const navigate = useNavigate();
	const { data: settings } = electronTrpc.servers.settings.useQuery();
	const { data: hosts } = electronTrpc.servers.list.useQuery();
	if (!settings) return null;
	if (!settings.enabled) {
		return (
			<div className="flex h-full items-center justify-center p-6">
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
	const visible = (hosts ?? []).filter(
		(alias) => !settings.hidden.includes(alias),
	);
	const open = (server: string | null) =>
		navigate({ to: "/servers", search: server ? { server } : {} });

	return (
		<div className="flex h-full min-h-0">
			<nav className="flex w-14 shrink-0 flex-col items-center gap-2 overflow-y-auto border-r py-3">
				<StripButton
					label={t({ message: "All servers" })}
					active={selected === null}
					onClick={() => open(null)}
					icon={<LuLayoutGrid className="size-4" />}
				/>
				<div className="h-px w-6 bg-border" />
				{visible.map((alias) => (
					<ServerStripButton
						key={alias}
						alias={alias}
						active={selected === alias}
						onClick={() => open(alias)}
					/>
				))}
			</nav>
			<main className="min-w-0 flex-1 overflow-y-auto p-6">
				{visible.length === 0 ? (
					<p className="text-sm text-muted-foreground">
						<Trans>
							No servers yet. Add a Host with its key to ~/.ssh/config and it
							appears here.
						</Trans>
					</p>
				) : selected && visible.includes(selected) ? (
					<ServerDetail alias={selected} />
				) : (
					<div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
						{visible.map((alias) => (
							<ServerCard
								key={alias}
								alias={alias}
								onOpen={() => open(alias)}
							/>
						))}
					</div>
				)}
			</main>
		</div>
	);
}

function StripButton({
	label,
	active,
	onClick,
	icon,
	dot,
}: {
	label: string;
	active: boolean;
	onClick: () => void;
	icon: React.ReactNode;
	dot?: string;
}) {
	return (
		<button
			type="button"
			title={label}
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
	);
}

function ServerStripButton({
	alias,
	active,
	onClick,
}: {
	alias: string;
	active: boolean;
	onClick: () => void;
}) {
	const { data } = useServerReading(alias);
	return (
		<StripButton
			label={alias}
			active={active}
			onClick={onClick}
			icon={
				<span className="rounded-md bg-muted px-1.5 py-1">
					{initials(alias)}
				</span>
			}
			dot={HEALTH_DOT[serverHealth(data)]}
		/>
	);
}

function StatusNote({
	result,
}: {
	result: Exclude<ServerReadResult, { status: "ok" }>;
}) {
	const { t } = useLingui();
	const text: Record<typeof result.status, string> = {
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
	detail,
}: {
	label: string;
	percent: number;
	detail?: string;
}) {
	return (
		<div className="grid grid-cols-[5rem_1fr_3rem] items-center gap-2 text-xs">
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
			<span className="text-right tabular-nums" title={detail}>
				{percent}%
			</span>
		</div>
	);
}

function ServerCard({ alias, onOpen }: { alias: string; onOpen: () => void }) {
	const { data } = useServerReading(alias);
	const history = useHistory(alias);
	const health = serverHealth(data);
	const reading = data?.status === "ok" ? data.reading : null;
	const disk = reading?.disks.length
		? reading.disks.reduce((a, b) => (b.percent > a.percent ? b : a))
		: null;
	return (
		<button
			type="button"
			onClick={onOpen}
			className="flex flex-col gap-3 rounded-xl border bg-card/40 p-4 text-left transition-colors hover:bg-fill-hover"
		>
			<div className="flex items-center gap-2">
				<span className={cn("size-2 rounded-full", HEALTH_DOT[health])} />
				<span className="truncate text-sm font-medium">{alias}</span>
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
							label={disk?.mount ?? "/"}
							percent={disk?.percent ?? null}
						/>
					</div>
					<Sparkline label="CPU" values={history.map((point) => point.cpu)} />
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

function ServerDetail({ alias }: { alias: string }) {
	const { t } = useLingui();
	const { data, refetch, isFetching } = useServerReading(
		alias,
		DETAIL_INTERVAL_MS,
	);
	const history = useHistory(alias);
	const openTerminal = electronTrpc.servers.openTerminal.useMutation();
	const reading = data?.status === "ok" ? data.reading : null;
	const health = serverHealth(data);
	return (
		<div className="flex max-w-4xl flex-col gap-4">
			<div className="flex flex-wrap items-center gap-2">
				<span className={cn("size-2.5 rounded-full", HEALTH_DOT[health])} />
				<h2 className="text-lg font-semibold">{alias}</h2>
				<HealthPill health={health} />
				{reading?.hostname && (
					<span className="text-xs text-muted-foreground">
						{reading.hostname}
						{reading.os ? ` · ${reading.os}` : ""}
					</span>
				)}
				<div className="ml-auto flex items-center gap-1">
					<Button
						size="sm"
						variant="outline"
						className="gap-1.5"
						onClick={() => openTerminal.mutate({ alias })}
					>
						<LuTerminal className="size-3.5" />
						<Trans>Open terminal</Trans>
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
				<StatusNote result={data} />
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
									label={t({ message: "Load (15 min)" })}
									percent={loadPercent(reading.load[2], reading.cpuCount)}
									detail={reading.load.map((n) => n.toFixed(2)).join(" · ")}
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
								label={t({ message: "Fullest disk" })}
								values={history.map((point) => point.disk)}
							/>
						</div>
						<div className="flex flex-col gap-2 rounded-xl border bg-card/40 p-4">
							{reading.disks.map((disk) => (
								<Meter
									key={disk.mount}
									label={disk.mount}
									percent={disk.percent}
									detail={`${formatKb(disk.usedKb)} / ${formatKb(disk.sizeKb)} · ${disk.type}`}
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
										<Trans>Up</Trans> {formatUptime(reading.uptimeSeconds)}
									</span>
								)}
							</div>
						</div>
						<p className="text-[10px] text-muted-foreground">
							<Trans>Charts cover this session, while the page is open.</Trans>
						</p>
					</>
				)
			)}
		</div>
	);
}
