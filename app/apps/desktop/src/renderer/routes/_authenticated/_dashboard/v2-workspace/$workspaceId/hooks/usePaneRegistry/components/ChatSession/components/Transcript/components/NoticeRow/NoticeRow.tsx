import { Trans } from "@lingui/react/macro";
import type { Notice } from "@organon/chat/protocol";
import { cn } from "@organon/ui/utils";
import { SkillNotice } from "./components/SkillNotice";

export function NoticeRow({ item }: { item: Notice }) {
	if (item.skill) return <SkillNotice itemId={item.id} skill={item.skill} />;
	return (
		<div
			className={cn(
				"text-xs",
				item.noticeKind === "error"
					? "text-destructive"
					: "text-muted-foreground",
			)}
		>
			{item.memoryUpdates ? (
				<Trans>Memory updated ({item.memoryUpdates}).</Trans>
			) : (
				(item.text ?? item.noticeKind)
			)}
		</div>
	);
}
