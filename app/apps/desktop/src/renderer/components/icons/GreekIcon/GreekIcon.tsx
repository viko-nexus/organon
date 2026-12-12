import type { ElementType } from "react";
import { GREEK_ICON_PATHS, type GreekIconName } from "./greek-icon-paths";

interface GreekIconProps {
	name: GreekIconName;
	className?: string;
}

/** Organon's Greek-symbol interface icons (docs/brand/README.md#icons), drawn like Lucide's. */
export function GreekIcon({ name, className }: GreekIconProps) {
	return (
		<svg
			xmlns="http://www.w3.org/2000/svg"
			viewBox="0 0 24 24"
			fill="none"
			stroke="currentColor"
			strokeWidth={1.75}
			strokeLinecap="round"
			strokeLinejoin="round"
			aria-hidden="true"
			className={className}
			// biome-ignore lint/security/noDangerouslySetInnerHtml: fixed paths from our own SVG files
			dangerouslySetInnerHTML={{ __html: GREEK_ICON_PATHS[name] }}
		/>
	);
}

/** A Greek icon as a component, for places that take an icon component. */
export function greekIcon(
	name: GreekIconName,
): ElementType<{ className?: string }> {
	const Icon = ({ className }: { className?: string }) => (
		<GreekIcon name={name} className={className} />
	);
	Icon.displayName = `GreekIcon(${name})`;
	return Icon;
}
