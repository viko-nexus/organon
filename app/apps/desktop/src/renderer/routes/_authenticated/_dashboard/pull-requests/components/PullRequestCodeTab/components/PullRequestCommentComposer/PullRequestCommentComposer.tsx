import type { AgentTarget } from "renderer/routes/_authenticated/_dashboard/components/AgentSessionPicker";
import { CommentComposer } from "renderer/routes/_authenticated/_dashboard/components/CommentComposer";

export type { AgentTarget } from "renderer/routes/_authenticated/_dashboard/components/AgentSessionPicker";

interface PullRequestCommentComposerProps {
	/** Short description of what the comment is anchored to ("Line 42"),
	 *  shown in the composer header. */
	contextLabel: string;
	hostUrl: string;
	/** Workspace currently linked to this PR, if any — drives whether the
	 *  agent picker offers an already-running session. Null means no
	 *  workspace exists yet for this PR, so the picker only offers "start
	 *  new session" (which the submit handler turns into a full workspace
	 *  create, not just a new terminal in an existing one). */
	linkedWorkspaceId: string | null;
	onCancel: () => void;
	onSubmit: (input: {
		comment: string;
		target: AgentTarget;
	}) => void | Promise<void>;
}

/**
 * The PR Code tab's comment for an agent. A PR may have no open workspace yet, so
 * `linkedWorkspaceId` may be null and the picker then offers only a new session.
 */
export function PullRequestCommentComposer({
	linkedWorkspaceId,
	...props
}: PullRequestCommentComposerProps) {
	return (
		<CommentComposer
			{...props}
			workspaceId={linkedWorkspaceId}
			className="pr-diff-comment font-sans"
		/>
	);
}
