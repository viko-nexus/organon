import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { app, nativeImage, session } from "electron";
import {
	type MessagesInstanceKey,
	type MessagesServiceId,
	messagesPartition,
	parseMessagesInstanceKey,
} from "shared/messages/catalog";

export const MAX_AVATAR_BYTES = 512 * 1024;
const AVATAR_SIZE = 64;

const PHOTO_HOSTS: Record<MessagesServiceId, (host: string) => boolean> = {
	whatsapp: (host) =>
		host === "pps.whatsapp.net" || host.endsWith(".cdn.whatsapp.net"),
	telegram: () => false,
	googlechat: (host) =>
		host.endsWith(".googleusercontent.com") || host.endsWith(".ggpht.com"),
};

export type AvatarSource =
	| { kind: "url"; url: string }
	| { kind: "data"; bytes: Buffer };

/** Only the service's own photo hosts, or a small image passed as data. */
export function checkAvatarSource(
	service: MessagesServiceId,
	source: string,
): AvatarSource | null {
	const data =
		/^data:image\/(png|jpeg|webp|gif);base64,([A-Za-z0-9+/=]+)$/.exec(source);
	if (data?.[2]) {
		const bytes = Buffer.from(data[2], "base64");
		return bytes.length > 0 && bytes.length <= MAX_AVATAR_BYTES
			? { kind: "data", bytes }
			: null;
	}
	let url: URL;
	try {
		url = new URL(source);
	} catch {
		return null;
	}
	if (url.protocol !== "https:" || !PHOTO_HOSTS[service](url.hostname)) {
		return null;
	}
	return { kind: "url", url: url.toString() };
}

function avatarFile(key: MessagesInstanceKey): string {
	return path.join(app.getPath("userData"), "messages-avatars", `${key}.png`);
}

/** Saves the account's photo at 64 px and returns it as a data URL. */
export async function saveMessagesAvatar(
	key: MessagesInstanceKey,
	source: string,
): Promise<string | null> {
	const parsed = parseMessagesInstanceKey(key);
	if (!parsed) return null;
	const checked = checkAvatarSource(parsed.service, source);
	if (!checked) return null;
	let bytes: Buffer;
	if (checked.kind === "data") {
		bytes = checked.bytes;
	} else {
		const messagesSession = session.fromPartition(
			messagesPartition(parsed.service, parsed.account),
		);
		const response = await messagesSession.fetch(checked.url);
		if (!response.ok) return null;
		bytes = Buffer.from(await response.arrayBuffer());
		if (bytes.length > MAX_AVATAR_BYTES) return null;
	}
	const image = nativeImage.createFromBuffer(bytes);
	if (image.isEmpty()) return null;
	const png = image
		.resize({ width: AVATAR_SIZE, height: AVATAR_SIZE, quality: "good" })
		.toPNG();
	const file = avatarFile(key);
	await mkdir(path.dirname(file), { recursive: true });
	await writeFile(file, png);
	return `data:image/png;base64,${png.toString("base64")}`;
}

export async function readMessagesAvatars(
	keys: MessagesInstanceKey[],
): Promise<Record<MessagesInstanceKey, string>> {
	const result: Record<MessagesInstanceKey, string> = {};
	for (const key of keys) {
		if (!parseMessagesInstanceKey(key)) continue;
		const png = await readFile(avatarFile(key)).catch(() => null);
		if (png) result[key] = `data:image/png;base64,${png.toString("base64")}`;
	}
	return result;
}

export async function deleteMessagesAvatar(key: MessagesInstanceKey) {
	if (!parseMessagesInstanceKey(key)) return;
	await rm(avatarFile(key), { force: true });
}
