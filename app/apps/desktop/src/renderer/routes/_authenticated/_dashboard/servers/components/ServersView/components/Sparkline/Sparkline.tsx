import { cn } from "@organon/ui/utils";

/** A small area chart of percentages (0–100), oldest on the left. */
export function Sparkline({
	values,
	className,
	height = 40,
	label,
}: {
	values: (number | null)[];
	className?: string;
	height?: number;
	label: string;
}) {
	const width = 240;
	const points = values
		.map((value, index) => ({ value, index }))
		.filter(
			(point): point is { value: number; index: number } =>
				point.value !== null,
		);
	const step = values.length > 1 ? width / (values.length - 1) : width;
	const y = (value: number) =>
		height - (Math.max(0, Math.min(100, value)) / 100) * (height - 2) - 1;
	const line = points
		.map((point) => `${point.index * step},${y(point.value)}`)
		.join(" ");
	const first = points[0];
	const lastPoint = points.at(-1);
	const last = lastPoint?.value;
	return (
		<div className={cn("flex flex-col gap-1", className)}>
			<div className="flex items-baseline justify-between text-[10px] text-muted-foreground">
				<span>{label}</span>
				<span className="tabular-nums">
					{last === undefined ? "—" : `${Math.round(last)}%`}
				</span>
			</div>
			<svg
				viewBox={`0 0 ${width} ${height}`}
				preserveAspectRatio="none"
				className="h-10 w-full overflow-visible"
				aria-hidden="true"
			>
				<line
					x1={0}
					x2={width}
					y1={y(90)}
					y2={y(90)}
					className="stroke-amber-500/40"
					strokeDasharray="3 3"
					strokeWidth={1}
				/>
				{first && lastPoint && points.length > 1 ? (
					<>
						<polygon
							points={`${first.index * step},${height} ${line} ${lastPoint.index * step},${height}`}
							className="fill-sky-500/15"
						/>
						<polyline
							points={line}
							fill="none"
							strokeWidth={1.5}
							className="stroke-sky-500"
							strokeLinejoin="round"
						/>
					</>
				) : (
					<text
						x={width / 2}
						y={height / 2}
						textAnchor="middle"
						className="fill-muted-foreground text-[9px]"
					>
						…
					</text>
				)}
			</svg>
		</div>
	);
}
