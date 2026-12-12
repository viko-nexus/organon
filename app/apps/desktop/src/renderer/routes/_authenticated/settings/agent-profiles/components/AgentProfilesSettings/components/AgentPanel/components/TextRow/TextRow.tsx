import { Input } from "@organon/ui/input";
import { Label } from "@organon/ui/label";
import { Textarea } from "@organon/ui/textarea";
import { useState } from "react";

/** A text field that saves when it loses focus, if it changed and is valid. */
export function TextRow({
	id,
	label,
	value,
	max,
	multiline,
	required,
	onSave,
}: {
	id: string;
	label: string;
	value: string;
	max: number;
	multiline: boolean;
	required: boolean;
	onSave: (value: string) => void;
}) {
	const [draft, setDraft] = useState(value);
	const save = () => {
		const next = draft.trim();
		if (next === value || (required && !next)) {
			setDraft(value);
			return;
		}
		onSave(next);
	};
	const props = {
		id,
		value: draft,
		maxLength: max,
		onBlur: save,
		onChange: (event: { target: { value: string } }) =>
			setDraft(event.target.value),
	};
	return (
		<div className="flex flex-col gap-1.5">
			<Label htmlFor={id}>{label}</Label>
			{multiline ? <Textarea rows={4} {...props} /> : <Input {...props} />}
		</div>
	);
}
