import { Plural, Trans } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { cn } from "@organon/ui/utils";
import { LuSave } from "react-icons/lu";
import { DocumentActions } from "../../../../../components/DocumentActions";

interface WorkbookFooterProps {
	filePath: string;
	sheetNames: string[];
	activeSheet: string;
	onSelectSheet: (name: string) => void;
	editCount: number;
	saving: boolean;
	onSave: () => void;
}

export function WorkbookFooter({
	filePath,
	sheetNames,
	activeSheet,
	onSelectSheet,
	editCount,
	saving,
	onSave,
}: WorkbookFooterProps) {
	return (
		<div className="flex shrink-0 items-center gap-2 border-t border-border px-2 py-1">
			<div className="flex min-w-0 flex-1 gap-1 overflow-x-auto">
				{sheetNames.map((name) => (
					<button
						key={name}
						type="button"
						onClick={() => onSelectSheet(name)}
						className={cn(
							"shrink-0 rounded px-2 py-0.5 text-xs text-muted-foreground hover:bg-accent/60",
							name === activeSheet &&
								"bg-accent font-medium text-accent-foreground",
						)}
					>
						{name}
					</button>
				))}
			</div>
			{editCount > 0 && (
				<>
					<span className="shrink-0 text-xs text-muted-foreground">
						<Plural
							value={editCount}
							one="# unsaved edit"
							other="# unsaved edits"
						/>
					</span>
					<Button size="xs" onClick={onSave} disabled={saving}>
						<LuSave />
						{saving ? <Trans>Saving…</Trans> : <Trans>Save</Trans>}
					</Button>
				</>
			)}
			<DocumentActions filePath={filePath} compact />
		</div>
	);
}
