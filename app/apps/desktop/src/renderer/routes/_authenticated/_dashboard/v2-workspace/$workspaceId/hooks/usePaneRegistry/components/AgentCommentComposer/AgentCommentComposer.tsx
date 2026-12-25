import { useWorkspaceHostUrl } from "renderer/hooks/host-service/useWorkspaceHostUrl";
import type { AgentTarget } from "renderer/routes/_authenticated/_dashboard/components/AgentSessionPicker";
import { CommentComposer } from "renderer/routes/_authenticated/_dashboard/components/CommentComposer";

export type {
	AgentSessionPlacement,
	AgentTarget,
} from "renderer/routes/_authenticated/_dashboard/components/AgentSessionPicker";

interface AgentCommentComposerProps {
	workspaceId: string;
	preferredTerminalId?: string;
	/** Short description of what the comment is anchored to ("Lines 3–7",
	 *  a selected element, …), shown in the composer header. */
	contextLabel: string;
	placeholder?: string;
	submitLabel?: string;
	onCancel: () => void;
	onSubmit: (input: {
		comment: string;
		target: AgentTarget;
	}) => void | Promise<void>;
}

/** The diff pane's comment for an agent, on the workspace's own sessions. */
export function AgentCommentComposer(props: AgentCommentComposerProps) {
	const hostUrl = useWorkspaceHostUrl(props.workspaceId);
	return (
		<CommentComposer
			{...props}
			hostUrl={hostUrl}
			className="diff-comment"
			shortcutHint
		/>
	);
}
