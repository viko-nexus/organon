import { nativeImage } from "electron";

/**
 * Paints a premultiplied 32-bit bitmap onto white, in place; true when any
 * pixel was not opaque. Channel order does not matter: every colour channel
 * gets the same `c + (255 - a)`.
 */
export function flattenBitmapOntoWhite(bitmap: Uint8Array): boolean {
	let changed = false;
	for (let i = 0; i + 3 < bitmap.length; i += 4) {
		const gap = 255 - (bitmap[i + 3] ?? 255);
		if (gap === 0) continue;
		changed = true;
		bitmap[i] = (bitmap[i] ?? 0) + gap;
		bitmap[i + 1] = (bitmap[i + 1] ?? 0) + gap;
		bitmap[i + 2] = (bitmap[i + 2] ?? 0) + gap;
		bitmap[i + 3] = 255;
	}
	return changed;
}

/**
 * A guest page that sets no background captures as transparent (a webview
 * composites over its host instead of Chrome's white), so a modal backdrop
 * turns into a dim see-through layer. Paint it on white, as Chrome shows it.
 */
export function flattenCaptureOntoWhite(
	image: Electron.NativeImage,
): Electron.NativeImage {
	const bitmap = image.toBitmap();
	const { width, height } = image.getSize();
	if (bitmap.length !== width * height * 4) return image;
	if (!flattenBitmapOntoWhite(bitmap)) return image;
	return nativeImage.createFromBitmap(bitmap, { width, height });
}
