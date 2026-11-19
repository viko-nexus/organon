import type { KeyboardEvent } from "react";

interface FormulaBarProps {
	address: string;
	value: string;
	editing: boolean;
	readOnly: boolean;
	onFocus: () => void;
	onChange: (text: string) => void;
	onCommit: () => void;
	onCancel: () => void;
}

export function FormulaBar({
	address,
	value,
	editing,
	readOnly,
	onFocus,
	onChange,
	onCommit,
	onCancel,
}: FormulaBarProps) {
	const handleKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
		if (event.key === "Enter") {
			event.preventDefault();
			onCommit();
		} else if (event.key === "Escape") {
			event.preventDefault();
			onCancel();
		}
	};

	return (
		<div className="flex h-8 shrink-0 items-center gap-2 border-b border-border bg-background px-2 text-xs">
			<div className="w-16 shrink-0 rounded border border-border px-2 py-1 text-center font-mono text-muted-foreground">
				{address}
			</div>
			<span className="shrink-0 font-serif text-muted-foreground italic">
				fx
			</span>
			<input
				value={value}
				readOnly={readOnly}
				onFocus={() => {
					if (!readOnly && !editing) onFocus();
				}}
				onChange={(event) => onChange(event.target.value)}
				onKeyDown={handleKeyDown}
				onBlur={() => {
					if (editing) onCommit();
				}}
				className="min-w-0 flex-1 rounded border border-border bg-background px-2 py-1 font-mono outline-none focus:border-[#217346]"
			/>
		</div>
	);
}
