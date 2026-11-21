import { cn } from "@organon/ui/utils";
import { SiGooglechat, SiTelegram, SiWhatsapp } from "react-icons/si";
import type { MessagesServiceId } from "shared/messages/catalog";

const ICONS = {
	whatsapp: { Icon: SiWhatsapp, color: "text-[#25D366]" },
	telegram: { Icon: SiTelegram, color: "text-[#26A5E4]" },
	googlechat: { Icon: SiGooglechat, color: "text-[#00AC47]" },
} satisfies Record<MessagesServiceId, unknown>;

export function MessagesServiceIcon({
	service,
	className,
}: {
	service: MessagesServiceId;
	className?: string;
}) {
	const { Icon, color } = ICONS[service];
	return <Icon aria-hidden="true" className={cn(color, className)} />;
}
