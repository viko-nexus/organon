import type { ShrinkImage } from "./profile";

const AVATAR_SIZE = 256;
const MAX_UNDECODED_BYTES = 1024 * 1024;

/** The parts of Electron's NativeImage that shrinking a picture uses. */
export interface AvatarImage {
	isEmpty(): boolean;
	getSize(): { width: number; height: number };
	resize(size: {
		width: number;
		height: number;
		quality?: "good" | "better" | "best";
	}): AvatarImage;
	toPNG(): Buffer;
	toJPEG(quality: number): Buffer;
}

/**
 * Scales a picture to fit 256 pixels. NativeImage reads PNG and JPEG only, so
 * a WebP is kept as it is when it is small.
 */
export function createAvatarShrinker(
	createFromBuffer: (image: Buffer) => AvatarImage,
): ShrinkImage {
	return (image, mimeType) => {
		const source = createFromBuffer(image);
		if (source.isEmpty()) {
			return mimeType === "image/webp" && image.length <= MAX_UNDECODED_BYTES
				? `data:image/webp;base64,${image.toString("base64")}`
				: null;
		}
		const { width, height } = source.getSize();
		const scale = Math.min(1, AVATAR_SIZE / Math.max(width, height));
		const small =
			scale < 1
				? source.resize({
						width: Math.max(1, Math.round(width * scale)),
						height: Math.max(1, Math.round(height * scale)),
						quality: "best",
					})
				: source;
		return mimeType === "image/jpeg"
			? `data:image/jpeg;base64,${small.toJPEG(85).toString("base64")}`
			: `data:image/png;base64,${small.toPNG().toString("base64")}`;
	};
}
