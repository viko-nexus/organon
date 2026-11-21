import { cn } from "@organon/ui/utils";
import type { ElementType } from "react";

export function MailFolderButton({
	label,
	icon: Icon,
	count,
	isSelected,
	onClick,
}: {
	label: string;
	icon: ElementType<{ className?: string }>;
	count?: number;
	isSelected: boolean;
	onClick: () => void;
}) {
	return (
		<button
			type="button"
			onClick={onClick}
			aria-current={isSelected ? "page" : undefined}
			className={cn(
				"flex h-7 w-full items-center gap-2 rounded-md px-2 text-[13px] transition-colors",
				isSelected
					? "bg-fill-selected text-foreground"
					: "text-muted-foreground hover:bg-fill-hover hover:text-foreground",
			)}
		>
			<Icon className="size-4 shrink-0" />
			<span className="flex-1 truncate text-left">{label}</span>
			{count ? (
				<span className="text-[11px] tabular-nums text-muted-foreground">
					{count}
				</span>
			) : null}
		</button>
	);
}
