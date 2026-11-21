import type { ServerStatus } from "./status";

/**
 * One reading of a Linux server, taken over SSH with a fixed read-only
 * script. The formulas follow Beszel (MIT) and Nezha (WTFPL), which take them
 * from gopsutil (BSD-3): CPU busy = total − idle − iowait between two
 * /proc/stat samples; memory used = MemTotal − MemAvailable; disk % =
 * used / (used + available); only real filesystems, one mount per device.
 * See docs/plan/servers-monitor.md.
 */
export const SERVER_READING_SCRIPT = `
echo @@uptime; cat /proc/uptime
echo @@stat1; head -n1 /proc/stat
sleep 1
echo @@stat2; head -n1 /proc/stat
echo @@cpus; grep -c '^processor' /proc/cpuinfo
echo @@meminfo; grep -E '^(MemTotal|MemAvailable|SwapTotal|SwapFree):' /proc/meminfo
echo @@loadavg; cat /proc/loadavg
echo @@df; df -P -k -T 2>/dev/null
echo @@hostname; hostname
echo @@os; ( . /etc/os-release 2>/dev/null && echo "$PRETTY_NAME" )
echo @@web
for u in nginx apache2 httpd caddy traefik haproxy; do
  l=$(systemctl show -p LoadState --value "$u.service" 2>/dev/null)
  [ "$l" = loaded ] && echo "$u $(systemctl show -p ActiveState --value "$u.service" 2>/dev/null)"
done
echo @@docker
if command -v docker >/dev/null 2>&1; then
  out=$(timeout 8 docker ps -a --format '{{.Names}}	{{.Image}}	{{.Status}}' 2>&1); code=$?
  printf '%s\n' "$out" | head -n 300
  echo @@dockerexit; echo "$code"
else
  echo @@nodocker
fi
`;

/** Filesystems that hold data; overlay, tmpfs and the like are left out. */
const REAL_FILESYSTEMS = new Set([
	"ext2",
	"ext3",
	"ext4",
	"xfs",
	"btrfs",
	"zfs",
	"f2fs",
	"jfs",
	"reiserfs",
	"bcachefs",
	"simfs",
]);

export interface ServerUsage {
	totalKb: number;
	usedKb: number;
	percent: number;
}

export interface ServerDisk {
	mount: string;
	type: string;
	sizeKb: number;
	usedKb: number;
	percent: number;
}

export interface ServerReading {
	hostname: string | null;
	os: string | null;
	uptimeSeconds: number | null;
	cpuCount: number | null;
	/** Busy share over the script's one-second window; null if unread. */
	cpuPercent: number | null;
	memory: ServerUsage | null;
	swap: ServerUsage | null;
	load: [number, number, number] | null;
	disks: ServerDisk[];
	/** Null when the reading had no Docker part. */
	containers: ServerContainers | null;
	/** Web server units systemd has loaded; null when the reading had no web part. */
	webServices: ServerWebService[] | null;
}

export interface ServerWebService {
	/** nginx, apache2, httpd, caddy, traefik or haproxy. */
	name: string;
	/** systemd's ActiveState: active, inactive, failed, activating… */
	state: string;
}

export type ContainerState =
	| "running"
	| "paused"
	| "restarting"
	| "exited"
	| "created"
	| "dead"
	| "other";

export interface ServerContainer {
	name: string;
	image: string;
	state: ContainerState;
	/** From the container's HEALTHCHECK; null when it has none. */
	health: "healthy" | "unhealthy" | "starting" | null;
	exitCode: number | null;
	/** Docker's own words, for example "Up 3 weeks (healthy)". */
	status: string;
}

/**
 * `docker ps -a` as the SSH user. Reading Docker needs that user in the
 * docker group or root; Organon never adds either.
 */
export type ServerContainers =
	| { state: "absent" }
	| { state: "denied"; message: string }
	| { state: "unavailable"; message: string }
	| { state: "ok"; items: ServerContainer[] };

function sections(text: string): Map<string, string[]> {
	const found = new Map<string, string[]>();
	let current: string[] | null = null;
	for (const line of text.split(/\r?\n/)) {
		const marker = /^@@(\w+)$/.exec(line.trim());
		if (marker?.[1]) {
			current = [];
			found.set(marker[1], current);
		} else if (current && line.trim()) {
			current.push(line.trim());
		}
	}
	return found;
}

function cpuSample(line: string | undefined) {
	const fields = line?.split(/\s+/).slice(1, 9).map(Number);
	if (!fields || fields.length < 4 || fields.some((n) => !Number.isFinite(n))) {
		return null;
	}
	const [
		user = 0,
		nice = 0,
		system = 0,
		idle = 0,
		iowait = 0,
		irq = 0,
		softirq = 0,
		steal = 0,
	] = fields;
	const total = user + nice + system + idle + iowait + irq + softirq + steal;
	return { total, busy: total - idle - iowait };
}

function percentOf(part: number, whole: number): number {
	return whole > 0 ? Math.round((part / whole) * 100) : 0;
}

function usage(
	totalKb: number | undefined,
	freeKb: number | undefined,
): ServerUsage | null {
	if (!totalKb || freeKb === undefined) return null;
	const usedKb = Math.max(0, totalKb - freeKb);
	return { totalKb, usedKb, percent: percentOf(usedKb, totalKb) };
}

const DOCKER_TIMEOUT_EXIT = 124;

function containerState(status: string): ContainerState {
	if (/^Up\b/.test(status)) {
		return /\(Paused\)/i.test(status) ? "paused" : "running";
	}
	if (/^Exited\b/.test(status)) return "exited";
	if (/^Restarting\b/.test(status)) return "restarting";
	if (/^Created\b/.test(status)) return "created";
	if (/^Dead\b/.test(status)) return "dead";
	return "other";
}

function containerFrom(line: string): ServerContainer | null {
	const [name, image, status] = line.split("\t");
	if (!name || image === undefined || !status) return null;
	const health = /\((healthy|unhealthy)\)/.exec(status)?.[1] as
		| "healthy"
		| "unhealthy"
		| undefined;
	const exitCode = /^Exited \((-?\d+)\)/.exec(status)?.[1];
	return {
		name,
		image,
		state: containerState(status),
		health: health ?? (/\(health: starting\)/.test(status) ? "starting" : null),
		exitCode: exitCode === undefined ? null : Number(exitCode),
		status,
	};
}

function parseContainers(
	parts: Map<string, string[]>,
): ServerContainers | null {
	if (parts.has("nodocker")) return { state: "absent" };
	const lines = parts.get("docker");
	if (!lines) return null;
	const exit = Number(parts.get("dockerexit")?.[0]);
	if (exit === DOCKER_TIMEOUT_EXIT) {
		return {
			state: "unavailable",
			message: "docker ps did not answer in time",
		};
	}
	if (Number.isFinite(exit) && exit !== 0) {
		const message =
			lines
				.filter((line) => !line.includes("\t"))
				.join(" ")
				.slice(0, 300) || `docker ps exited with ${exit}`;
		return /permission denied/i.test(message)
			? { state: "denied", message }
			: { state: "unavailable", message };
	}
	return {
		state: "ok",
		items: lines
			.map(containerFrom)
			.filter((item): item is ServerContainer => item !== null),
	};
}

export function parseServerReading(text: string): ServerReading {
	const parts = sections(text);
	const first = (name: string) => parts.get(name)?.[0];

	const a = cpuSample(first("stat1"));
	const b = cpuSample(first("stat2"));
	const totalDelta = a && b ? b.total - a.total : 0;
	const cpuPercent =
		a && b && totalDelta > 0 && b.busy >= a.busy
			? Math.min(100, percentOf(b.busy - a.busy, totalDelta))
			: null;

	const meminfo = new Map<string, number>();
	for (const line of parts.get("meminfo") ?? []) {
		const match = /^(\w+):\s+(\d+)/.exec(line);
		if (match?.[1] && match[2]) meminfo.set(match[1], Number(match[2]));
	}

	const loadFields = first("loadavg")?.split(/\s+/).slice(0, 3).map(Number);
	const load =
		loadFields?.length === 3 && loadFields.every(Number.isFinite)
			? (loadFields as [number, number, number])
			: null;

	const disks: ServerDisk[] = [];
	const devices = new Set<string>();
	for (const line of (parts.get("df") ?? []).slice(1)) {
		const fields = line.split(/\s+/);
		if (fields.length < 7) continue;
		const [device = "", type = "", size, used, available] = fields;
		const mount = fields.slice(6).join(" ");
		if (!REAL_FILESYSTEMS.has(type) || devices.has(device)) continue;
		devices.add(device);
		const usedKb = Number(used);
		const availableKb = Number(available);
		disks.push({
			mount,
			type,
			sizeKb: Number(size),
			usedKb,
			percent: percentOf(usedKb, usedKb + availableKb),
		});
	}

	const uptime = Number(first("uptime")?.split(/\s+/)[0]);
	const cpuCount = Number(first("cpus"));
	return {
		hostname: first("hostname") ?? null,
		os: first("os") ?? null,
		uptimeSeconds: Number.isFinite(uptime) ? Math.floor(uptime) : null,
		cpuCount: Number.isFinite(cpuCount) && cpuCount > 0 ? cpuCount : null,
		cpuPercent,
		memory: usage(meminfo.get("MemTotal"), meminfo.get("MemAvailable")),
		swap: usage(meminfo.get("SwapTotal"), meminfo.get("SwapFree")),
		load,
		disks,
		containers: parseContainers(parts),
		webServices:
			parts.get("web")?.flatMap((line) => {
				const [name, state] = line.split(/\s+/);
				return name && state ? [{ name, state }] : [];
			}) ?? null,
	};
}

export type ServerReadResult =
	| { status: "ok"; reading: ServerReading; readAt: number }
	| {
			status: Exclude<ServerStatus, "ok">;
			message: string;
	  };
