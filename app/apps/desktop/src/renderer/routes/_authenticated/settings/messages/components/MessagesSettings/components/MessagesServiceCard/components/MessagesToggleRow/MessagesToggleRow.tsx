import { Switch } from "@organon/ui/switch";
import { cn } from "@organon/ui/utils";

export function MessagesToggleRow({
	label,
	checked,
	disabled,
	onChange,
}: {
	label: string;
	checked: boolean;
	disabled?: boolean;
	onChange: (checked: boolean) => void;
}) {
	return (
		<div className="flex items-center justify-between gap-4">
			<span className={cn("text-sm", disabled && "text-muted-foreground")}>
				{label}
			</span>
			<Switch
				aria-label={label}
				checked={checked}
				disabled={disabled}
				onCheckedChange={onChange}
			/>
		</div>
	);
}
