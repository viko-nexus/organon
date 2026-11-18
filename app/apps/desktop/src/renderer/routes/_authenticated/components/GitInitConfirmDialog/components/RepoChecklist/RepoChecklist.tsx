import { Trans } from "@lingui/react/macro";
import { Checkbox } from "@organon/ui/checkbox";
import { Label } from "@organon/ui/label";

interface RepoChecklistProps {
	folderPath: string;
	repoPaths: string[];
	selected: ReadonlySet<string>;
	onChange: (selected: Set<string>) => void;
}

function relativeTo(folderPath: string, repoPath: string): string {
	const prefix = `${folderPath.replace(/[\\/]+$/, "")}/`;
	return repoPath.startsWith(prefix) ? repoPath.slice(prefix.length) : repoPath;
}

export function RepoChecklist({
	folderPath,
	repoPaths,
	selected,
	onChange,
}: RepoChecklistProps) {
	const allSelected = selected.size === repoPaths.length;

	const toggle = (repoPath: string, checked: boolean) => {
		const next = new Set(selected);
		if (checked) next.add(repoPath);
		else next.delete(repoPath);
		onChange(next);
	};

	return (
		<div className="flex flex-col gap-2">
			<div className="flex items-center gap-2 border-b pb-2">
				<Checkbox
					id="repo-checklist-all"
					checked={allSelected}
					onCheckedChange={(value) =>
						onChange(value === true ? new Set(repoPaths) : new Set())
					}
				/>
				<Label htmlFor="repo-checklist-all" className="font-normal">
					<Trans>Select all</Trans>
				</Label>
			</div>
			<ul className="flex max-h-64 flex-col gap-1.5 overflow-y-auto pr-1">
				{repoPaths.map((repoPath, index) => {
					const id = `repo-checklist-${index}`;
					return (
						<li key={repoPath} className="flex items-center gap-2">
							<Checkbox
								id={id}
								checked={selected.has(repoPath)}
								onCheckedChange={(value) => toggle(repoPath, value === true)}
							/>
							<Label
								htmlFor={id}
								className="truncate font-mono text-xs font-normal"
								title={repoPath}
							>
								{relativeTo(folderPath, repoPath)}
							</Label>
						</li>
					);
				})}
			</ul>
		</div>
	);
}
