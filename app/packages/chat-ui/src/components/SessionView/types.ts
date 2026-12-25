/** An edited message: the message it replaces, its new text, and the conversation before it. */
export type ChatEditRequest = {
	itemId: string;
	messageText: string;
	transcript: string;
};
