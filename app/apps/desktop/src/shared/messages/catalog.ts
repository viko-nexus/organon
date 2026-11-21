export const MESSAGES_SERVICE_IDS = [
	"whatsapp",
	"telegram",
	"googlechat",
] as const;

export type MessagesServiceId = (typeof MESSAGES_SERVICE_IDS)[number];

export interface MessagesServiceDefinition {
	id: MessagesServiceId;
	name: string;
	url: string;
	/** Its recipe reports muted chats, not groups, as indirect messages. */
	mutedAsIndirect: boolean;
}

/** Signed-in accounts per service; each one is a page in memory while awake. */
export const MESSAGES_MAX_ACCOUNTS = 5;

export const MESSAGES_SERVICES: Record<
	MessagesServiceId,
	MessagesServiceDefinition
> = {
	whatsapp: {
		id: "whatsapp",
		name: "WhatsApp",
		url: "https://web.whatsapp.com/",
		mutedAsIndirect: true,
	},
	telegram: {
		id: "telegram",
		name: "Telegram",
		url: "https://web.telegram.org/",
		mutedAsIndirect: false,
	},
	googlechat: {
		id: "googlechat",
		name: "Google Chat",
		url: "https://chat.google.com/",
		mutedAsIndirect: false,
	},
};

export function isMessagesServiceId(
	value: unknown,
): value is MessagesServiceId {
	return (
		typeof value === "string" &&
		(MESSAGES_SERVICE_IDS as readonly string[]).includes(value)
	);
}

const PARTITION_PREFIX = "persist:messages-";

export function messagesPartition(
	service: MessagesServiceId,
	account: number,
): string {
	return `${PARTITION_PREFIX}${messagesInstanceKey(service, account)}`;
}

export function isMessagesPartition(partition: string): boolean {
	return (
		partition.startsWith(PARTITION_PREFIX) &&
		parseMessagesInstanceKey(partition.slice(PARTITION_PREFIX.length)) !== null
	);
}

/** One signed-in account of one service, e.g. "whatsapp-1". */
export type MessagesInstanceKey = string;

export function messagesInstanceKey(
	service: MessagesServiceId,
	account: number,
): MessagesInstanceKey {
	return `${service}-${account}`;
}

export function parseMessagesInstanceKey(
	key: string,
): { service: MessagesServiceId; account: number } | null {
	const match = /^([a-z]+)-([1-9]\d*)$/.exec(key);
	if (!match || !isMessagesServiceId(match[1])) return null;
	return { service: match[1], account: Number(match[2]) };
}
