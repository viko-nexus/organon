import { useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { DialogFooter } from "@organon/ui/dialog";
import { Input } from "@organon/ui/input";
import { Label } from "@organon/ui/label";
import { Textarea } from "@organon/ui/textarea";
import { type ReactNode, useId, useState } from "react";
import type { SkillRevision } from "../../../../hooks/useSkillLibrary";

export interface SkillDraft {
	slug: string;
	description: string;
	instructions: string;
	expectedRevision: number;
}

/** Writes a new skill, or the next version of `latest`, whose name stays. */
export function SkillForm({
	latest,
	saving,
	onSave,
	onCancel,
}: {
	latest: SkillRevision | null;
	saving: boolean;
	onSave: (skill: SkillDraft) => void;
	onCancel: () => void;
}) {
	const { t } = useLingui();
	const id = useId();
	const [name, setName] = useState(latest?.slug ?? "");
	const [description, setDescription] = useState(latest?.description ?? "");
	const [instructions, setInstructions] = useState(latest?.instructions ?? "");
	const slug = name.replace(/-+$/, "");
	const complete = !!slug && !!description.trim() && !!instructions.trim();
	const changed =
		description.trim() !== latest?.description ||
		instructions.trim() !== latest?.instructions;

	const field = (
		key: string,
		label: string,
		hint: string,
		input: ReactNode,
	) => (
		<div className="flex flex-col gap-1.5">
			<Label htmlFor={`${id}-${key}`}>{label}</Label>
			{input}
			<p id={`${id}-${key}-hint`} className="text-xs text-muted-foreground">
				{hint}
			</p>
		</div>
	);
	const props = (key: string) => ({
		id: `${id}-${key}`,
		"aria-describedby": `${id}-${key}-hint`,
	});

	return (
		<form
			className="flex flex-col gap-4"
			onSubmit={(event) => {
				event.preventDefault();
				onSave({
					slug,
					description,
					instructions,
					expectedRevision: latest?.revision ?? 0,
				});
			}}
		>
			{!latest &&
				field(
					"name",
					t({ message: "Name" }),
					t({ message: "Lowercase letters, digits and hyphens." }),
					<Input
						{...props("name")}
						value={name}
						maxLength={64}
						placeholder="release-notes"
						onChange={(event) =>
							setName(
								event.target.value
									.toLowerCase()
									.replace(/[^a-z0-9]+/g, "-")
									.replace(/^-/, ""),
							)
						}
					/>,
				)}
			{field(
				"description",
				t({ message: "Description" }),
				t({
					message:
						"What it does and when to use it. The agent picks a skill by this text.",
				}),
				<Textarea
					{...props("description")}
					rows={2}
					value={description}
					maxLength={1024}
					onChange={(event) => setDescription(event.target.value)}
				/>,
			)}
			{field(
				"instructions",
				t({ message: "Instructions" }),
				t({ message: "The steps the agent follows, and how it checks them." }),
				<Textarea
					{...props("instructions")}
					rows={10}
					className="max-h-[35vh] font-mono text-xs"
					value={instructions}
					onChange={(event) => setInstructions(event.target.value)}
				/>,
			)}
			<DialogFooter>
				<Button
					type="button"
					variant="ghost"
					disabled={saving}
					onClick={onCancel}
				>
					{t({ message: "Cancel" })}
				</Button>
				<Button type="submit" disabled={saving || !complete || !changed}>
					{latest
						? t({ message: "Save new version" })
						: t({ message: "Create skill" })}
				</Button>
			</DialogFooter>
		</form>
	);
}
