import { TRPCError } from "@trpc/server";
import type { LocalIdentity } from "./identity";
import type { LocalProcedure } from "./procedures";

const MAX_NAME_LENGTH = 100;
const MAX_IMAGE_BYTES = 10 * 1024 * 1024;
const IMAGE_DATA_URL =
	/^data:(image\/(?:png|jpeg|webp));base64,([A-Za-z0-9+/]+=*)$/;

/** A small picture as a data URL, or null when `image` is not one it can read. */
export type ShrinkImage = (image: Buffer, mimeType: string) => string | null;

function badRequest(message: string): never {
	throw new TRPCError({ code: "BAD_REQUEST", message });
}

/** The local user's own name and picture, kept in the identity file. */
export function createProfileProcedures(
	identity: LocalIdentity,
	persist: () => void,
	shrinkImage: ShrinkImage,
): Record<string, LocalProcedure> {
	return {
		"user.updateProfile": {
			type: "mutation",
			resolve: (input) => {
				const { name } = (input ?? {}) as { name?: unknown };
				const trimmed = typeof name === "string" ? name.trim() : "";
				if (!trimmed || trimmed.length > MAX_NAME_LENGTH) {
					badRequest("Name must be 1 to 100 characters");
				}
				identity.userName = trimmed;
				persist();
				return { success: true };
			},
		},
		"user.uploadAvatar": {
			type: "mutation",
			resolve: (input) => {
				const { fileData } = (input ?? {}) as { fileData?: unknown };
				const match =
					typeof fileData === "string" ? IMAGE_DATA_URL.exec(fileData) : null;
				const [, mimeType = "", base64 = ""] = match ?? [];
				if (!match || (base64.length * 3) / 4 > MAX_IMAGE_BYTES) {
					badRequest("Use a PNG, JPEG or WebP picture up to 10 MB");
				}
				const url = shrinkImage(Buffer.from(base64, "base64"), mimeType);
				if (!url) badRequest("The picture could not be read");
				identity.userImage = url;
				persist();
				return { url };
			},
		},
	};
}
