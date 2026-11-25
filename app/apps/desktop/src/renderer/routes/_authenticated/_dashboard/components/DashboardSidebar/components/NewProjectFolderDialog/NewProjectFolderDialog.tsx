import { Trans, useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from "@organon/ui/dialog";
import { Input } from "@organon/ui/input";
import { useEffect, useState } from "react";

interface NewProjectFolderDialogProps {
	open: boolean;
	onOpenChange: (open: boolean) => void;
	/** Where the folder is made, such as /Users/me/Projects. */
	parentPath: string;
	/** Resolves false when the folder was refused; the dialog then stays open. */
	onCreate: (name: string) => Promise<boolean>;
}

/** Names a new folder in the projects root; it is made on disk (D-67). */
export function NewProjectFolderDialog({
	open,
	onOpenChange,
	parentPath,
	onCreate,
}: NewProjectFolderDialogProps) {
	const { t } = useLingui();
	const [name, setName] = useState("");
	const [isCreating, setIsCreating] = useState(false);

	useEffect(() => {
		if (open) setName("");
	}, [open]);

	const submit = async () => {
		if (!name.trim() || isCreating) return;
		setIsCreating(true);
		const created = await onCreate(name.trim());
		setIsCreating(false);
		if (created) onOpenChange(false);
	};

	return (
		<Dialog open={open} onOpenChange={onOpenChange}>
			<DialogContent className="max-w-[420px]">
				<DialogHeader>
					<DialogTitle>
						<Trans>New Folder</Trans>
					</DialogTitle>
					{/* The folder is made on disk, here. */}
					<DialogDescription className="break-all font-mono text-xs">
						{parentPath}
					</DialogDescription>
				</DialogHeader>
				<form
					onSubmit={(event) => {
						event.preventDefault();
						void submit();
					}}
				>
					<Input
						autoFocus
						value={name}
						onChange={(event) => setName(event.target.value)}
						placeholder={t({ message: "Name" })}
						aria-label={t({ message: "Name" })}
						maxLength={100}
					/>
					<DialogFooter className="mt-4">
						<Button
							type="button"
							variant="ghost"
							onClick={() => onOpenChange(false)}
						>
							<Trans>Cancel</Trans>
						</Button>
						<Button type="submit" disabled={!name.trim() || isCreating}>
							<Trans>Create</Trans>
						</Button>
					</DialogFooter>
				</form>
			</DialogContent>
		</Dialog>
	);
}
