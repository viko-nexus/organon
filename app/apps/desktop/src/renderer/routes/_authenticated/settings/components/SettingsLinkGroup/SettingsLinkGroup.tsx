import { cn } from "@organon/ui/utils";
import { type ReactNode, useId } from "react";

export function SettingsLinkGroup({
	title,
	action,
	children,
	navigation,
	className,
}: {
	title: ReactNode;
	action?: ReactNode;
	children: ReactNode;
	navigation?: boolean;
	className?: string;
}) {
	const heading = useId();
	return (
		<section
			aria-labelledby={heading}
			className={cn(!navigation && "space-y-2", className)}
		>
			<div
				className={
					navigation ? undefined : "flex items-center justify-between gap-3"
				}
			>
				<h3
					id={heading}
					className={
						navigation
							? "text-[10px] font-semibold text-muted-foreground uppercase tracking-[0.075em] px-3 mb-1"
							: "text-sm font-semibold"
					}
				>
					{title}
				</h3>
				{action}
			</div>
			{children}
		</section>
	);
}
