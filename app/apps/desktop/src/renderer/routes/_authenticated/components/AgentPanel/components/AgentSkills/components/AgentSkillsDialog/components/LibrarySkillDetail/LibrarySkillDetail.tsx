import { useLingui } from "@lingui/react/macro";
import { errorMessage } from "@organon/i18n/errors";
import { formatDateTime } from "@organon/i18n/format";
import { Button } from "@organon/ui/button";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@organon/ui/select";
import { useState } from "react";
import type { AgentSkill } from "../../../../hooks/useAgentSkills";
import {
	type SkillRevision,
	useSkillRevision,
} from "../../../../hooks/useSkillLibrary";
import { GiveButton } from "../GiveButton";

/** A library skill as it was at each version. */
export function LibrarySkillDetail({
	hostUrl,
	slug,
	has,
	disabled,
	onGive,
	onEdit,
	onDelete,
}: {
	hostUrl: string | null;
	slug: string;
	has: AgentSkill | undefined;
	disabled: boolean;
	onGive: (skill: SkillRevision) => void;
	onEdit: (latest: SkillRevision) => void;
	onDelete: () => void;
}) {
	const { t } = useLingui();
	const [revision, setRevision] = useState<number>();
	const query = useSkillRevision(hostUrl, slug, revision);
	const skill = query.data;
	// A version that cannot be read leaves the others, and Delete.
	const failed = query.isError && (
		<p role="alert" className="text-sm text-destructive">
			{errorMessage(query.error)}
		</p>
	);
	const deleteButton = (
		<Button size="sm" variant="ghost" disabled={disabled} onClick={onDelete}>
			{t({ message: "Delete" })}
		</Button>
	);
	if (!skill) {
		return (
			failed && (
				<div className="flex flex-col items-start gap-3">
					{failed}
					{deleteButton}
				</div>
			)
		);
	}
	const loading = query.isPlaceholderData;
	const latest = skill.revisions[0]?.revision;
	const versionLabel = ({
		revision,
		savedAt,
	}: SkillRevision["revisions"][number]) => {
		const date = savedAt === null ? "" : formatDateTime(savedAt);
		return t({ message: `Version ${revision} · ${date}` });
	};
	return (
		<div className="flex min-h-0 flex-col gap-3">
			<div className="flex flex-wrap items-center gap-2">
				<Select
					value={String(revision ?? skill.revision)}
					onValueChange={(next) => setRevision(Number(next))}
				>
					<SelectTrigger size="sm" aria-label={t({ message: "Version" })}>
						<SelectValue />
					</SelectTrigger>
					<SelectContent>
						{skill.revisions.map((entry) => (
							<SelectItem key={entry.revision} value={String(entry.revision)}>
								{versionLabel(entry)}
							</SelectItem>
						))}
					</SelectContent>
				</Select>
				<div className="ml-auto flex items-center gap-2">
					{deleteButton}
					{skill.revision === latest && !loading && (
						<Button
							size="sm"
							variant="outline"
							disabled={disabled}
							onClick={() => onEdit(skill)}
						>
							{t({ message: "Edit" })}
						</Button>
					)}
					<GiveButton
						slug={slug}
						revision={skill.revision}
						has={has}
						disabled={disabled || loading}
						onGive={() => onGive(skill)}
					/>
				</div>
			</div>
			{failed || (
				<>
					<p className="text-sm text-muted-foreground">{skill.description}</p>
					<pre className="max-h-[40vh] overflow-y-auto whitespace-pre-wrap break-words rounded-lg border border-border p-3 font-mono text-xs select-text">
						{skill.instructions}
					</pre>
					{skill.files.length > 1 && (
						<p className="break-words text-xs text-muted-foreground">
							{skill.files.join(", ")}
						</p>
					)}
				</>
			)}
		</div>
	);
}
