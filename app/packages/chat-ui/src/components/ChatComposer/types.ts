import type {
	AvailableCommand,
	SessionConfigOption,
	SessionUsage,
	UserContent,
} from "@organon/chat/protocol";
import type { Ref } from "react";
import type { AgentSwitcher } from "../ModelPicker";
import type { SessionMode } from "../ModePicker";
import type { ComposerDraft, PromptInputHandle } from "../PromptInput";
import type { ChatForkTarget } from "../Transcript/components/ReplyFooter";

export type ComposerTarget = {
	name: string;
	disabledReason?: string;
	onStop?: () => void;
};

export type ComposerHandle = Pick<
	PromptInputHandle,
	"restoreDraft" | "addFiles" | "focus"
> & {
	returnFocus: (recallHistory?: boolean) => void;
	/** Opens the model picker on this agent's models only. */
	openModelPicker: () => void;
};

export type ComposerProps = {
	workspaceId: string;
	/** This chat's own session, left out of the chats it can mention. */
	sessionId?: string;
	presetId?: string;
	draftKey: string;
	draftPersisted?: boolean;
	inputRef?: Ref<ComposerHandle>;
	availableCommands: AvailableCommand[];
	configOptions?: SessionConfigOption[];
	onSetConfigOption?: (configId: string, value: string) => unknown;
	onModelPickerOpenChange?: (open: boolean) => void;
	agentSwitcher?: AgentSwitcher;
	modes?: SessionMode[];
	currentModeId?: string;
	onSetMode?: (modeId: string) => void;
	onSend: (
		content: UserContent[],
		options: { steer: boolean; draft: ComposerDraft },
	) => unknown;
	/** Opens the pane header's chat history picker, as `/resume` does. */
	onOpenHistory?: () => void;
	onNewChat?: () => void;
	onFork?: (target: ChatForkTarget) => void;
	canForkToWorktree?: boolean;
	onOpenFind?: () => void;
	history?: string[];
	/** A likely next prompt, greyed out while the composer is empty (D-71). */
	promptSuggestion?: string | null;
	isActive?: boolean;
	placeholder?: string;
	disabled?: boolean;
	onCancelTurn?: (() => void) | null;
	target?: ComposerTarget;
	escapeGoesBack?: boolean;
	onEnterDrawer?: (options: { actionableOnly: boolean }) => boolean;
	sessionUsage?: SessionUsage | null;
	turnRunning?: boolean;
	/** Has the agent write a handoff, then opens a new chat from it. */
	onContinueInNewChat?: () => void;
	onContinueInNewChatLocally?: () => void;
	/** A prompt is on its way: Stop shows, disabled until there is a turn to stop. */
	promptPending?: boolean;
	awaitingBackground?: boolean;
	terminalId?: string;
	agentLabel?: string;
	/** A usage limit holds the chat; its notice sits above the composer. */
	usageLimited?: boolean;
};
