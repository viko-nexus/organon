import { Trans, useLingui } from "@lingui/react/macro";
import { errorMessage } from "@organon/i18n/errors";
import { Button } from "@organon/ui/button";
import { toast } from "@organon/ui/sonner";
import { workspaceTrpc } from "@organon/workspace-client";

interface InitializeGitPanelProps {
	projectId: string | null;
}

/** Stands in for Changes on a folder without git (phase 12, D-77). */
export function InitializeGitPanel({ projectId }: InitializeGitPanelProps) {
	const { t } = useLingui();
	const initializeGit = workspaceTrpc.project.initializeGit.useMutation({
		onError: (error) => {
			const reason = errorMessage(error);
			toast.error(t({ message: `Could not initialize git: ${reason}` }));
		},
	});

	return (
		<div className="flex flex-1 flex-col items-center justify-center gap-3 p-6 text-center">
			<p className="max-w-64 text-sm text-muted-foreground">
				<Trans>
					This folder is not a git repository. Initialize git to see changes,
					branches and commits.
				</Trans>
			</p>
			<Button
				size="sm"
				disabled={!projectId || initializeGit.isPending}
				onClick={() => {
					if (projectId) initializeGit.mutate({ projectId });
				}}
			>
				<Trans>Initialize git</Trans>
			</Button>
		</div>
	);
}
