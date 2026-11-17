import { parseEnvContent } from "@organon/shared/env-file";

export { type EnvEntry, parseEnvContent } from "@organon/shared/env-file";

export function isValidEnvContent(text: string): boolean {
	return !text.includes("\0") && parseEnvContent(text).length > 0;
}
