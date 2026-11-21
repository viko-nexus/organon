import { electronTrpcClient } from "renderer/lib/trpc-client";
import { MessagesWebviews } from "./messagesWebviews";
import { createServiceActions } from "./serviceActions";

export type {
	MessagesBadgeReport,
	MessagesNotificationReport,
} from "./messagesWebviews";
export { notificationContent } from "./notificationContent";
export { planRuntimeActions } from "./planRuntimeActions";

export const messagesWebviews = new MessagesWebviews(async (partition) => {
	await electronTrpcClient.messages.prepare.mutate({ partition });
});

export const messagesServiceActions = createServiceActions(messagesWebviews);
