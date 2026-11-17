import type { Notice } from "@organon/chat/protocol";
import { cn } from "@organon/ui/utils";

export function NoticeRow({ item }: { item: Notice }) {
	return (
		<div
			className={cn(
				"text-xs",
				item.noticeKind === "error"
					? "text-destructive"
					: "text-muted-foreground",
			)}
		>
			{item.text ?? item.noticeKind}
		</div>
	);
}
