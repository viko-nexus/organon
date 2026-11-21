import type { MessagesServiceSettings } from "shared/messages/settings";
import type { MessagesNotificationReport } from "../messagesWebviews";

export function notificationContent(
	service: MessagesServiceSettings,
	notification: MessagesNotificationReport,
	labels: { serviceName: string; hiddenBody: string },
): { title: string; subtitle?: string; body: string; silent: boolean } | null {
	if (!service.enabled || !service.notifications) return null;
	return service.showPreview
		? {
				title: notification.title || labels.serviceName,
				subtitle: labels.serviceName,
				body: notification.body,
				silent: !service.sound,
			}
		: {
				title: labels.serviceName,
				body: labels.hiddenBody,
				silent: !service.sound,
			};
}
