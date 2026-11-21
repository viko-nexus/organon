import { mkdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";

/** Mail passwords, each encrypted with the OS keychain key, in one file. */
export function createMailSecrets(options: {
	/** Read on each use: Electron moves userData after this module loads. */
	file: () => string;
	encrypt: (plain: string) => Buffer;
	decrypt: (data: Buffer) => string;
}) {
	const read = async (): Promise<Record<string, string>> => {
		try {
			const parsed = JSON.parse(await readFile(options.file(), "utf8"));
			return typeof parsed === "object" && parsed !== null ? parsed : {};
		} catch {
			return {};
		}
	};
	const write = async (data: Record<string, string>) => {
		const file = options.file();
		await mkdir(path.dirname(file), { recursive: true });
		await writeFile(file, JSON.stringify(data), { mode: 0o600 });
	};
	return {
		async get(accountId: string): Promise<string | null> {
			const value = (await read())[accountId];
			if (typeof value !== "string") return null;
			try {
				return options.decrypt(Buffer.from(value, "base64"));
			} catch {
				return null;
			}
		},
		async set(accountId: string, password: string): Promise<void> {
			const data = await read();
			data[accountId] = options.encrypt(password).toString("base64");
			await write(data);
		},
		async delete(accountId: string): Promise<void> {
			const data = await read();
			delete data[accountId];
			await write(data);
		},
	};
}
