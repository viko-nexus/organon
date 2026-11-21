import { Tooltip, TooltipContent, TooltipTrigger } from "@organon/ui/tooltip";
import { cn } from "@organon/ui/utils";
import type { ElementType } from "react";

export function MailToolbarButton({
	label,
	icon: Icon,
	isActive = false,
	onClick,
}: {
	label: string;
	icon: ElementType<{ className?: string }>;
	isActive?: boolean;
	onClick: () => void;
}) {
	return (
		<Tooltip delayDuration={400}>
			<TooltipTrigger asChild>
				<button
					type="button"
					aria-label={label}
					aria-pressed={isActive}
					onMouseDown={(event) => event.preventDefault()}
					onClick={onClick}
					className={cn(
						"flex size-7 items-center justify-center rounded text-muted-foreground transition-colors hover:bg-fill-hover hover:text-foreground",
						isActive && "bg-fill-selected text-foreground",
					)}
				>
					<Icon className="size-4" />
				</button>
			</TooltipTrigger>
			<TooltipContent>{label}</TooltipContent>
		</Tooltip>
	);
}
