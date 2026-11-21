import { cn } from "@organon/ui/utils";
import { MessagesServiceIcon } from "renderer/components/MessagesServiceIcon";
import type { MessagesServiceId } from "shared/messages/catalog";

/** The account's own photo with the service logo on it, or the logo alone. */
export function MessagesAccountIcon({
	service,
	avatar,
	className,
}: {
	service: MessagesServiceId;
	avatar: string | null;
	className?: string;
}) {
	if (!avatar) {
		return <MessagesServiceIcon service={service} className={className} />;
	}
	return (
		<span className={cn("relative inline-flex shrink-0", className)}>
			<img
				src={avatar}
				alt=""
				className="size-full rounded-full object-cover"
				draggable={false}
			/>
			<span className="absolute -bottom-0.5 -left-0.5 flex size-[45%] items-center justify-center rounded-full bg-background">
				<MessagesServiceIcon service={service} className="size-[85%]" />
			</span>
		</span>
	);
}
