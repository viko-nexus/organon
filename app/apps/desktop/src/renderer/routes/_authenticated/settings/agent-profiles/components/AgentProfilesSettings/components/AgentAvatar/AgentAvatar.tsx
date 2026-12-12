import { cn } from "@organon/ui/utils";

const HUES = [12, 38, 145, 190, 215, 265, 300, 340];

/** An agent's initial on a colour picked from its id, until avatars can be uploaded. */
export function AgentAvatar({
	id,
	name,
	className,
}: {
	id: string;
	name: string;
	className?: string;
}) {
	let hash = 0;
	for (const char of id) hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
	const hue = HUES[hash % HUES.length];
	return (
		<span
			aria-hidden
			className={cn(
				"inline-flex shrink-0 items-center justify-center rounded-lg font-semibold text-white",
				className,
			)}
			style={{ backgroundColor: `hsl(${hue} 55% 45%)` }}
		>
			{name.trim().charAt(0).toUpperCase() || "?"}
		</span>
	);
}
