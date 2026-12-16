import { useLingui } from "@lingui/react/macro";
import { errorMessage } from "@organon/i18n/errors";
import { Button } from "@organon/ui/button";
import { Label } from "@organon/ui/label";
import { Textarea } from "@organon/ui/textarea";
import { useState } from "react";

interface Field {
	id: string;
	label: string;
	value: string;
	max?: number;
	placeholder?: string;
	/** Rules and commands, where every character counts. */
	mono?: boolean;
}

/**
 * Long text that is read first, then edited with an explicit Save or Cancel. A failed save keeps
 * the draft, and a value that changed elsewhere meanwhile is pointed out before it is replaced.
 */
export function EditableSection({
	title,
	hint,
	fields,
	check,
	onSave,
}: {
	title: string;
	hint: string;
	fields: readonly Field[];
	/** What is wrong with the drafts, if anything. */
	check?: (values: string[]) => string | null;
	onSave: (values: string[]) => Promise<unknown>;
}) {
	const { t } = useLingui();
	const [edit, setEdit] = useState<{
		base: string[];
		drafts: string[];
	} | null>(null);
	const [error, setError] = useState<string | null>(null);
	const [saving, setSaving] = useState(false);
	const values = fields.map((field) => field.value);
	const changedElsewhere =
		!saving && edit?.base.some((base, index) => base !== values[index]);

	const save = async () => {
		if (!edit) return;
		const drafts = edit.drafts.map((draft) => draft.trim());
		const problem = check?.(drafts) ?? null;
		setError(problem);
		if (problem) return;
		setSaving(true);
		try {
			await onSave(drafts);
			setEdit(null);
		} catch (cause) {
			setError(errorMessage(cause, t({ message: "Failed to save" })));
		} finally {
			setSaving(false);
		}
	};

	return (
		<section className="flex flex-col gap-3">
			<div className="flex items-center justify-between gap-4">
				<h3 className="text-sm font-semibold">{title}</h3>
				{!edit && (
					<Button
						variant="outline"
						size="sm"
						aria-label={t({ message: `Edit ${title}` })}
						onClick={() => {
							setError(null);
							setEdit({ base: values, drafts: values });
						}}
					>
						{t({ message: "Edit" })}
					</Button>
				)}
			</div>
			<p className="text-xs text-muted-foreground">{hint}</p>
			{fields.map((field, index) => (
				<div key={field.id} className="flex flex-col gap-1.5">
					{fields.length > 1 && (
						<Label htmlFor={edit ? field.id : undefined}>{field.label}</Label>
					)}
					{edit ? (
						<Textarea
							id={field.id}
							aria-label={field.label}
							rows={fields.length > 1 ? 4 : 12}
							className={field.mono ? "font-mono text-xs" : undefined}
							value={edit.drafts[index]}
							maxLength={field.max}
							placeholder={field.placeholder}
							disabled={saving}
							onChange={(event) =>
								setEdit({
									...edit,
									drafts: edit.drafts.with(index, event.target.value),
								})
							}
						/>
					) : field.value ? (
						<p
							className={`max-h-60 select-text overflow-y-auto whitespace-pre-wrap break-words rounded-md border border-border px-3 py-2 ${
								field.mono ? "font-mono text-xs" : "text-sm"
							}`}
						>
							{field.value}
						</p>
					) : (
						<p className="text-sm text-muted-foreground">
							{t({ message: "None" })}
						</p>
					)}
				</div>
			))}
			{edit && changedElsewhere && (
				<output className="block text-xs text-muted-foreground">
					{t({
						message:
							"This was changed somewhere else while you were editing. Saving replaces that change.",
					})}
				</output>
			)}
			{error && (
				<p role="alert" className="text-xs text-destructive">
					{error}
				</p>
			)}
			{edit && (
				<div className="flex justify-end gap-2">
					<Button
						variant="ghost"
						size="sm"
						disabled={saving}
						onClick={() => {
							setError(null);
							setEdit(null);
						}}
					>
						{t({ message: "Cancel" })}
					</Button>
					<Button size="sm" disabled={saving} onClick={() => void save()}>
						{t({ message: "Save" })}
					</Button>
				</div>
			)}
		</section>
	);
}
