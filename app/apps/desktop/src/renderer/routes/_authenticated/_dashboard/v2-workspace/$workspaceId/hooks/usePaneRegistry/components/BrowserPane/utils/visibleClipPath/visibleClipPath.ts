interface Box {
	top: number;
	left: number;
	width: number;
	height: number;
}

// The webview is hoisted out of the pane tree, so it does not inherit the
// clipping of the containers its placeholder sits in.
// An occluder is app UI that must paint over the webview (the page layer,
// phase 22); its area is cut away. A clip path holds one rectangle, so an
// occluder that leaves an L shape or a hole hides the whole webview.
/** A pinch zoom's transform on the webview; see applyPageViewportZoom. */
interface ZoomFrame {
	scale: number;
	left: number;
	top: number;
	width: number;
	height: number;
}

export function visibleClipPath(
	box: Box,
	clips: Box[],
	occluders: Box[] = [],
	zoom: ZoomFrame | null = null,
): string {
	let top = box.top;
	let left = box.left;
	let right = box.left + box.width;
	let bottom = box.top + box.height;
	for (const clip of clips) {
		top = Math.max(top, clip.top);
		left = Math.max(left, clip.left);
		right = Math.min(right, clip.left + clip.width);
		bottom = Math.min(bottom, clip.top + clip.height);
	}
	for (const occluder of occluders) {
		if (right <= left || bottom <= top) break;
		const oLeft = occluder.left;
		const oRight = occluder.left + occluder.width;
		const oTop = occluder.top;
		const oBottom = occluder.top + occluder.height;
		if (oRight <= left || oLeft >= right || oBottom <= top || oTop >= bottom) {
			continue;
		}
		const spansHeight = oTop <= top && oBottom >= bottom;
		const spansWidth = oLeft <= left && oRight >= right;
		if (spansHeight && oLeft <= left) left = Math.max(left, oRight);
		else if (spansHeight && oRight >= right) right = Math.min(right, oLeft);
		else if (spansWidth && oTop <= top) top = Math.max(top, oBottom);
		else if (spansWidth && oBottom >= bottom) bottom = Math.min(bottom, oTop);
		else return "inset(50%)";
	}
	if (right <= left || bottom <= top) return "inset(50%)";
	const insets = [
		top - box.top,
		box.left + box.width - right,
		box.top + box.height - bottom,
		left - box.left,
	];
	if (zoom) {
		// The clip applies before the zoom's transform: map the screen insets
		// into the element's pixels, inside the zoom's own visible area.
		const [t, r, b, l] = insets.map((inset) => Math.max(0, inset));
		const { scale, width, height } = zoom;
		return `inset(${(zoom.top + t) / scale}px ${width - (zoom.left + width - r) / scale}px ${height - (zoom.top + height - b) / scale}px ${(zoom.left + l) / scale}px)`;
	}
	if (insets.every((inset) => inset <= 0)) return "";
	return `inset(${insets.map((inset) => `${Math.max(0, inset)}px`).join(" ")})`;
}

export function clippingAncestorRects(element: Element): Box[] {
	const rects: Box[] = [];
	for (
		let ancestor = element.parentElement;
		ancestor && ancestor !== document.body;
		ancestor = ancestor.parentElement
	) {
		const style = getComputedStyle(ancestor);
		if (style.overflowX === "visible" && style.overflowY === "visible") {
			continue;
		}
		rects.push(ancestor.getBoundingClientRect());
	}
	return rects;
}
