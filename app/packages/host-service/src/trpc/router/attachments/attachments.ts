import { randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";
import {
	MAX_ATTACHMENT_BYTES,
	MAX_ATTACHMENTS,
	MAX_INLINE_ATTACHMENT_BYTES,
} from "@organon/shared/attachment-limits";
import { TRPCError } from "@trpc/server";
import mimeTypes from "mime-types";
import { z } from "zod";
import { protectedProcedure, router } from "../../index";
import { needsRustHost } from "../agent-profiles";
import { type CloudAttachment, downloadAttachment } from "./download";
import {
	type AttachmentMetadata,
	deleteAttachment,
	handOutAttachment,
	indexAttachmentFileId,
	prepareAttachmentTarget,
	writeAttachment,
	writeAttachmentMetadata,
} from "./storage";

const uploadInputSchema = z.object({
	data: z.object({
		kind: z.literal("base64"),
		data: z.string().min(1),
	}),
	mediaType: z.string(),
	originalFilename: z.string().optional(),
});

const FALLBACK_MEDIA_TYPE = "application/octet-stream";

/**
 * A media type the store can name a file with. `getAttachmentFilePath`
 * derives the extension from it and throws on one it doesn't know, so a
 * client's unrecognized type becomes the generic binary rather than a
 * failed write.
 */
function mediaTypeOf(declared: string): string {
	return mimeTypes.extension(declared) ? declared : FALLBACK_MEDIA_TYPE;
}

/**
 * Cheap size estimate from a base64 string without allocating the
 * decoded buffer. Used to reject oversized uploads before Buffer.from
 * spikes memory.
 */
function estimateDecodedBase64Bytes(value: string): number {
	const padding = value.endsWith("==") ? 2 : value.endsWith("=") ? 1 : 0;
	return Math.floor((value.length * 3) / 4) - padding;
}

export const attachmentsRouter = router({
	/**
	 * Upload a single attachment to per-org host storage. Returns an
	 * opaque `attachmentId` callers reference in agent prompts. The
	 * renderer never sees the on-disk path.
	 */
	upload: protectedProcedure.input(uploadInputSchema).mutation(({ input }) => {
		const mediaType = mediaTypeOf(input.mediaType);

		// Reject before allocating the decoded buffer so a 1GB base64
		// payload doesn't spike host memory only to be rejected at the end.
		if (
			estimateDecodedBase64Bytes(input.data.data) > MAX_INLINE_ATTACHMENT_BYTES
		) {
			throw new TRPCError({
				code: "PAYLOAD_TOO_LARGE",
				message: `Attachment exceeds ${MAX_INLINE_ATTACHMENT_BYTES} bytes`,
			});
		}

		// Buffer.from(..., "base64") never throws on invalid input — it
		// silently drops unrecognized characters. We rely on bytes.length
		// (post-decode) to catch payloads that decode to nothing.
		const bytes = Buffer.from(input.data.data, "base64");
		if (bytes.length === 0) {
			throw new TRPCError({
				code: "BAD_REQUEST",
				message: "Attachment is empty",
			});
		}

		const now = Date.now();
		const metadata: AttachmentMetadata = {
			attachmentId: randomUUID(),
			mediaType,
			originalFilename: input.originalFilename,
			sizeBytes: bytes.length,
			createdAt: now,
			lastUsedAt: now,
		};

		// Buffer already extends Uint8Array; no need to wrap.
		writeAttachment(bytes, metadata);

		return {
			attachmentId: metadata.attachmentId,
			originalFilename: metadata.originalFilename,
			mediaType: metadata.mediaType,
			sizeBytes: metadata.sizeBytes,
		};
	}),

	/**
	 * An attachment's bytes, so a client can show what was sent. Capped like
	 * an upload: the bytes cross the relay as base64.
	 */
	read: protectedProcedure
		.input(z.object({ attachmentId: z.string().uuid() }))
		.query(async ({ input }) => {
			const resolved = handOutAttachment(input.attachmentId);
			if (!resolved) {
				throw new TRPCError({
					code: "NOT_FOUND",
					message: "Attachment not found",
				});
			}
			const { path, metadata } = resolved;
			if (metadata.sizeBytes > MAX_INLINE_ATTACHMENT_BYTES) {
				throw new TRPCError({
					code: "PAYLOAD_TOO_LARGE",
					message: `Attachment exceeds ${MAX_INLINE_ATTACHMENT_BYTES} bytes`,
				});
			}
			return {
				mediaType: metadata.mediaType,
				data: (await readFile(path)).toString("base64"),
			};
		}),

	/**
	 * Delete an attachment by id. Idempotent — succeeds whether or not
	 * the directory still exists. Treat as cleanup; don't rely on it to
	 * confirm the row was present.
	 */
	delete: protectedProcedure
		.input(z.object({ attachmentId: z.string().uuid() }))
		.mutation(({ input }) => {
			deleteAttachment(input.attachmentId);
			return { success: true as const };
		}),

	// Answered by the Rust host (app-rs worktree_attachments.rs), for callers on this machine.
	writeIntoWorktree: protectedProcedure
		.input(
			z.object({
				worktreePath: z.string().min(1),
				items: z
					.array(
						z.discriminatedUnion("kind", [
							z.object({
								kind: z.literal("path"),
								sourcePath: z.string().min(1),
							}),
							z.object({
								kind: z.literal("base64"),
								name: z.string(),
								data: z.string().max(Math.ceil(MAX_ATTACHMENT_BYTES / 3) * 4),
							}),
						]),
					)
					.min(1)
					.max(MAX_ATTACHMENTS),
			}),
		)
		.mutation(
			():
				| { ok: true; paths: string[] }
				| {
						ok: false;
						index: number;
						problem: "missing" | "not-a-file" | "unreadable";
				  } => needsRustHost(),
		),
});

export type AttachmentUploadResult = {
	attachmentId: string;
	/** Set when the bytes came from cloud storage: the identity a reader without this host resolves. */
	fileId?: string;
	originalFilename?: string;
	mediaType: string;
	sizeBytes: number;
};

/** Pulls cloud uploads into this host's attachment store. */
export async function importCloudAttachments(
	ctx: {
		api: {
			attachment: {
				resolve: {
					mutate: (input: { fileIds: string[] }) => Promise<CloudAttachment[]>;
				};
			};
		};
	},
	fileIds: string[],
): Promise<AttachmentUploadResult[]> {
	const resolved = await ctx.api.attachment.resolve.mutate({ fileIds });
	const results: AttachmentUploadResult[] = [];
	for (const attachment of resolved) {
		const now = Date.now();
		const metadata = {
			attachmentId: randomUUID(),
			fileId: attachment.fileId,
			mediaType: mediaTypeOf(attachment.contentType),
			originalFilename: attachment.name,
			sizeBytes: attachment.sizeBytes,
			createdAt: now,
			lastUsedAt: now,
		} satisfies AttachmentMetadata;
		await downloadAttachment(attachment, prepareAttachmentTarget(metadata));
		writeAttachmentMetadata(metadata);
		indexAttachmentFileId(metadata);
		results.push({
			attachmentId: metadata.attachmentId,
			fileId: metadata.fileId,
			originalFilename: metadata.originalFilename,
			mediaType: metadata.mediaType,
			sizeBytes: metadata.sizeBytes,
		});
	}
	return results;
}
