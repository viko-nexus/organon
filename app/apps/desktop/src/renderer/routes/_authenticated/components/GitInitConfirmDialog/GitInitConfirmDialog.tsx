import { Plural, Trans } from "@lingui/react/macro";
import {
	AlertDialog,
	AlertDialogContent,
	AlertDialogDescription,
	AlertDialogFooter,
	AlertDialogHeader,
	AlertDialogTitle,
} from "@organon/ui/alert-dialog";
import { Button } from "@organon/ui/button";
import { useEffect, useState } from "react";
import { getBaseName } from "renderer/lib/pathBasename";
import { useGitInitConfirmStore } from "renderer/stores/git-init-confirm";
import { RepoChecklist } from "./components/RepoChecklist";

/**
 * Asks what to do with a folder the user picked to import that isn't a git
 * repo yet: import the repositories inside it, or `git init` it. Driven
 * imperatively by `useGitInitConfirmStore.request()` from the folder-first
 * import flow; mounted once in the authenticated layout so it covers every
 * route that can start the flow (dashboard, onboarding, File menu) — #6666.
 */
export function GitInitConfirmDialog() {
	const isOpen = useGitInitConfirmStore((s) => s.isOpen);
	const repoPath = useGitInitConfirmStore((s) => s.repoPath);
	const childRepoPaths = useGitInitConfirmStore((s) => s.childRepoPaths);
	const resolve = useGitInitConfirmStore((s) => s.resolve);
	const registerConsumer = useGitInitConfirmStore((s) => s.registerConsumer);
	// Keeps the last request on screen while the dialog fades out, after the
	// store has already cleared it.
	const [view, setView] = useState({ repoPath, childRepoPaths });
	const [selected, setSelected] = useState<Set<string>>(new Set());
	if (
		isOpen &&
		(view.repoPath !== repoPath || view.childRepoPaths !== childRepoPaths)
	) {
		setView({ repoPath, childRepoPaths });
		setSelected(new Set(childRepoPaths));
	}

	useEffect(() => registerConsumer(), [registerConsumer]);

	const folderName = view.repoPath ? getBaseName(view.repoPath) : "this folder";
	const hasChildRepos = view.childRepoPaths.length > 0;
	const selectedCount = selected.size;
	const cancel = () => resolve({ kind: "cancel" });
	const init = () => resolve({ kind: "init" });
	const importSelected = () =>
		resolve({
			kind: "importRepos",
			repoPaths: view.childRepoPaths.filter((path) => selected.has(path)),
		});

	const folderLabel = (
		<span className="font-medium text-foreground select-text cursor-text">
			{folderName}
		</span>
	);

	return (
		<AlertDialog
			open={isOpen}
			onOpenChange={(open) => {
				if (!open) cancel();
			}}
		>
			<AlertDialogContent>
				{hasChildRepos && view.repoPath ? (
					<>
						<AlertDialogHeader>
							<AlertDialogTitle>
								<Trans>Add the repositories in {folderName}?</Trans>
							</AlertDialogTitle>
							<AlertDialogDescription asChild>
								<p>
									<Trans>
										{folderLabel} isn't a git repository, but it holds
										repositories. Each one you choose becomes its own project.
									</Trans>
								</p>
							</AlertDialogDescription>
						</AlertDialogHeader>
						<RepoChecklist
							folderPath={view.repoPath}
							repoPaths={view.childRepoPaths}
							selected={selected}
							onChange={setSelected}
						/>
						<AlertDialogFooter className="sm:justify-between">
							<Button variant="ghost" onClick={init}>
								<Trans>Initialize git here instead</Trans>
							</Button>
							<div className="flex gap-2">
								<Button variant="outline" onClick={cancel}>
									<Trans>Cancel</Trans>
								</Button>
								<Button disabled={selectedCount === 0} onClick={importSelected}>
									<Plural
										value={selectedCount}
										one="Add # project"
										other="Add # projects"
									/>
								</Button>
							</div>
						</AlertDialogFooter>
					</>
				) : (
					<>
						<AlertDialogHeader>
							<AlertDialogTitle>Initialize git repository?</AlertDialogTitle>
							<AlertDialogDescription asChild>
								<p>
									{folderLabel} isn't a git repository yet. Initialize git here
									and import it?
								</p>
							</AlertDialogDescription>
						</AlertDialogHeader>
						<AlertDialogFooter>
							<Button variant="outline" onClick={cancel}>
								Cancel
							</Button>
							<Button onClick={init}>Initialize &amp; import</Button>
						</AlertDialogFooter>
					</>
				)}
			</AlertDialogContent>
		</AlertDialog>
	);
}
