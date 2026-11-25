import { cn } from "@organon/ui/utils";

/** Same lines as the server health: amber from 90%, red from 98%. */
export function gaugeTone(percent: number): string {
	if (percent >= 98) return "text-red-500";
	if (percent >= 90) return "text-amber-500";
	if (percent >= 70) return "text-sky-500";
	return "text-emerald-500";
}

/** A ring that fills with a percentage, the figure in its middle. */
export function RingGauge({
	percent,
	label,
	detail,
	text,
	size = 72,
}: {
	percent: number | null;
	label: string;
	detail?: string;
	/** Shown in the middle instead of the percentage. */
	text?: string;
	size?: number;
}) {
	const stroke = Math.max(4, Math.round(size / 11));
	const radius = (size - stroke) / 2;
	const circumference = 2 * Math.PI * radius;
	const value = percent === null ? 0 : Math.max(0, Math.min(100, percent));
	return (
		<div className="flex flex-col items-center gap-1" title={detail}>
			<div className="relative" style={{ width: size, height: size }}>
				<svg
					width={size}
					height={size}
					viewBox={`0 0 ${size} ${size}`}
					className="-rotate-90"
					aria-hidden="true"
				>
					<circle
						cx={size / 2}
						cy={size / 2}
						r={radius}
						fill="none"
						strokeWidth={stroke}
						className="stroke-muted"
					/>
					{percent !== null && (
						<circle
							cx={size / 2}
							cy={size / 2}
							r={radius}
							fill="none"
							strokeWidth={stroke}
							strokeLinecap="round"
							stroke="currentColor"
							strokeDasharray={`${(value / 100) * circumference} ${circumference}`}
							className={cn(
								"transition-[stroke-dasharray] duration-500",
								gaugeTone(value),
							)}
						/>
					)}
				</svg>
				<span
					className="absolute inset-0 flex items-center justify-center font-semibold tabular-nums"
					// A longer text, such as "4.6 GB", gets a smaller size to fit the ring.
					style={{
						fontSize: Math.max(
							10,
							Math.round(size / (text && text.length > 4 ? 5.5 : 4.5)),
						),
					}}
				>
					{percent === null ? "—" : (text ?? `${Math.round(value)}%`)}
				</span>
			</div>
			<span className="max-w-[6rem] truncate text-[10px] text-muted-foreground">
				{label}
			</span>
		</div>
	);
}
