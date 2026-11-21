import { mkdir, readFile, rm, stat, writeFile } from "node:fs/promises";
import path from "node:path";
import { app, nativeImage } from "electron";

const AVATAR_SIZE = 64;
const MAX_SOURCE_BYTES = 10 * 1000 * 1000;
const ACCOUNT_ID = /^[A-Za-z0-9-]{1,64}$/;

function avatarFile(accountId: string): string {
	return path.join(app.getPath("userData"), "mail-avatars", `${accountId}.png`);
}

const asDataUrl = (png: Buffer) =>
	`data:image/png;base64,${png.toString("base64")}`;

/** Saves a picture the user chose, at 64 px, as the account's photo. */
export async function saveMailAvatar(
	accountId: string,
	sourcePath: string,
): Promise<string | null> {
	if (!ACCOUNT_ID.test(accountId)) return null;
	const info = await stat(sourcePath).catch(() => null);
	if (!info?.isFile() || info.size > MAX_SOURCE_BYTES) return null;
	const image = nativeImage.createFromPath(sourcePath);
	if (image.isEmpty()) return null;
	const { width, height } = image.getSize();
	const side = Math.min(width, height);
	const square = image.crop({
		x: Math.floor((width - side) / 2),
		y: Math.floor((height - side) / 2),
		width: side,
		height: side,
	});
	const png = square
		.resize({ width: AVATAR_SIZE, height: AVATAR_SIZE, quality: "good" })
		.toPNG();
	const file = avatarFile(accountId);
	await mkdir(path.dirname(file), { recursive: true });
	await writeFile(file, png);
	return asDataUrl(png);
}

export async function readMailAvatars(
	accountIds: string[],
): Promise<Record<string, string>> {
	const result: Record<string, string> = {};
	for (const id of accountIds) {
		if (!ACCOUNT_ID.test(id)) continue;
		const png = await readFile(avatarFile(id)).catch(() => null);
		if (png) result[id] = asDataUrl(png);
	}
	return result;
}

export async function deleteMailAvatar(accountId: string): Promise<void> {
	if (!ACCOUNT_ID.test(accountId)) return;
	await rm(avatarFile(accountId), { force: true });
}
