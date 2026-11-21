import { Tooltip, TooltipContent, TooltipTrigger } from "@organon/ui/tooltip";
import { cn } from "@organon/ui/utils";
import type { ReactNode } from "react";

export function MailStripButton({
	label,
	detail,
	count,
	hasProblem = false,
	isSelected,
	onClick,
	children,
}: {
	label: string;
	detail?: string | null;
	count: number;
	hasProblem?: boolean;
	isSelected: boolean;
	onClick: () => void;
	children: ReactNode;
}) {
	return (
		<Tooltip delayDuration={300}>
			<TooltipTrigger asChild>
				<button
					type="button"
					aria-label={label}
					aria-current={isSelected ? "page" : undefined}
					onClick={onClick}
					className={cn(
						"relative flex size-9 items-center justify-center rounded-lg transition-colors",
						isSelected ? "bg-fill-selected" : "hover:bg-fill-hover",
					)}
				>
					{children}
					{count > 0 && (
						<span className="absolute -top-1 -right-1 flex h-4 min-w-4 items-center justify-center rounded-full bg-red-500 px-1 text-[10px] font-semibold tabular-nums text-white">
							{count > 99 ? "99+" : count}
						</span>
					)}
					{hasProblem && (
						<span
							data-problem
							className="absolute right-0.5 bottom-0.5 size-1.5 rounded-full bg-amber-500"
						/>
					)}
				</button>
			</TooltipTrigger>
			<TooltipContent side="right" className="max-w-72">
				<div className="flex flex-col">
					<span>{label}</span>
					{detail && <span className="text-muted-foreground">{detail}</span>}
				</div>
			</TooltipContent>
		</Tooltip>
	);
}
