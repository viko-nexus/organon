import { Tooltip, TooltipContent, TooltipTrigger } from "@organon/ui/tooltip";
import type { ElementType } from "react";

export function MailActionButton({
	label,
	icon: Icon,
	onClick,
	disabled,
}: {
	label: string;
	icon: ElementType<{ className?: string }>;
	onClick: () => void;
	disabled?: boolean;
}) {
	return (
		<Tooltip delayDuration={300}>
			<TooltipTrigger asChild>
				<button
					type="button"
					aria-label={label}
					disabled={disabled}
					onClick={onClick}
					className="flex size-7 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-fill-hover disabled:opacity-40"
				>
					<Icon className="size-4" />
				</button>
			</TooltipTrigger>
			<TooltipContent>{label}</TooltipContent>
		</Tooltip>
	);
}
