import { execFile } from "node:child_process";
import os from "node:os";
import { promisify } from "node:util";
import type { RemoteAccessProvider } from "@organon/local-db";

const execFileAsync = promisify(execFile);

/** Cloudflare Mesh device range set in the Zero Trust dashboard (D-19). */
export const CLOUDFLARE_MESH_RANGE = "10.250.0.0/24";
/** Tailscale gives every device an address in the CGNAT range. */
export const TAILSCALE_RANGE = "100.64.0.0/10";
const SCREEN_SHARING_PORT = 5900;

export interface RemoteAccessStatus {
	provider: RemoteAccessProvider;
	/** This Mac's address on the chosen network; null when not connected. */
	address: string | null;
	/** Null where it cannot be read (not macOS). */
	screenSharing: boolean | null;
}

const toNumber = (ip: string): number | null => {
	const parts = ip.split(".").map(Number);
	if (
		parts.length !== 4 ||
		parts.some((part) => !Number.isInteger(part) || part < 0 || part > 255)
	) {
		return null;
	}
	return (
		(((parts[0] ?? 0) << 24) |
			((parts[1] ?? 0) << 16) |
			((parts[2] ?? 0) << 8) |
			(parts[3] ?? 0)) >>>
		0
	);
};

export function ipv4InCidr(ip: string, cidr: string): boolean {
	const [base = "", bits = "32"] = cidr.split("/");
	const address = toNumber(ip);
	const network = toNumber(base);
	const prefix = Number(bits);
	if (address === null || network === null || !(prefix >= 0 && prefix <= 32)) {
		return false;
	}
	const mask = prefix === 0 ? 0 : (~0 << (32 - prefix)) >>> 0;
	return (address & mask) === (network & mask);
}

export function rangeFor(provider: RemoteAccessProvider): string {
	return provider === "tailscale" ? TAILSCALE_RANGE : CLOUDFLARE_MESH_RANGE;
}

/** The first IPv4 address of this machine inside the provider's range. */
export function findProviderAddress(
	provider: RemoteAccessProvider,
	interfaces: NodeJS.Dict<os.NetworkInterfaceInfo[]>,
): string | null {
	const range = rangeFor(provider);
	for (const entries of Object.values(interfaces)) {
		for (const entry of entries ?? []) {
			if (entry.family === "IPv4" && ipv4InCidr(entry.address, range)) {
				return entry.address;
			}
		}
	}
	return null;
}

/** True when `netstat -an -p tcp` shows something listening on port 5900. */
export function isScreenSharingListening(netstat: string): boolean {
	const port = new RegExp(`[.:]${SCREEN_SHARING_PORT}\\s`);
	return netstat
		.split("\n")
		.some((line) => /\bLISTEN\b/.test(line) && port.test(line));
}

async function readScreenSharing(): Promise<boolean | null> {
	if (process.platform !== "darwin") return null;
	try {
		const { stdout } = await execFileAsync("/usr/sbin/netstat", [
			"-an",
			"-p",
			"tcp",
		]);
		return isScreenSharingListening(stdout);
	} catch {
		return null;
	}
}

export async function readRemoteAccessStatus(
	provider: RemoteAccessProvider,
): Promise<RemoteAccessStatus> {
	return {
		provider,
		address: findProviderAddress(provider, os.networkInterfaces()),
		screenSharing: await readScreenSharing(),
	};
}
