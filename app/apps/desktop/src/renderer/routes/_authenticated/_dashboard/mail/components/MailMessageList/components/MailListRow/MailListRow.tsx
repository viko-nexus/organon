import { useLingui } from "@lingui/react/macro";
import { formatClockTime, formatDateTime } from "@organon/i18n/format";
import { Checkbox } from "@organon/ui/checkbox";
import { cn } from "@organon/ui/utils";
import type { MouseEvent } from "react";
import { LuStar } from "react-icons/lu";
import { MailAccountAvatar } from "renderer/components/MailAccountAvatar";
import type { MailSummary } from "shared/mail/types";

function formatWhen(iso: string | null): string {
	if (!iso) return "";
	const date = new Date(iso);
	return date.toDateString() === new Date().toDateString()
		? formatClockTime(date)
		: formatDateTime(date, { day: "numeric", month: "short" });
}

export function MailListRow({
	message,
	account,
	isOpen,
	isChecked,
	onClick,
	onCheck,
}: {
	message: MailSummary;
	account: { email: string; name: string; avatar: string | null } | null;
	isOpen: boolean;
	isChecked: boolean;
	onClick: (event: MouseEvent) => void;
	onCheck: (event: MouseEvent) => void;
}) {
	const { t } = useLingui();
	const sender = message.from?.name || message.from?.address || "—";
	return (
		<li
			className={cn(
				"group flex items-start gap-2 border-b border-border px-2 py-2 transition-colors",
				isChecked
					? "bg-fill-selected/70"
					: isOpen
						? "bg-fill-selected"
						: "hover:bg-fill-hover",
			)}
		>
			<Checkbox
				aria-label={t({ message: `Select email from ${sender}` })}
				checked={isChecked}
				onClick={onCheck}
				className={cn(
					"mt-0.5 shrink-0",
					!isChecked && "opacity-40 group-hover:opacity-100",
				)}
			/>
			<button
				type="button"
				onClick={onClick}
				className="flex min-w-0 flex-1 flex-col gap-0.5 text-left"
			>
				<span className="flex items-center gap-2">
					{!message.seen && (
						<span className="size-2 shrink-0 rounded-full bg-blue-500" />
					)}
					<span
						className={cn(
							"flex-1 truncate text-[13px]",
							message.seen ? "text-muted-foreground" : "font-semibold",
						)}
					>
						{sender}
					</span>
					{message.flagged && (
						<LuStar className="size-3 shrink-0 fill-amber-400 text-amber-400" />
					)}
					<span className="shrink-0 text-[11px] text-muted-foreground">
						{formatWhen(message.date)}
					</span>
				</span>
				<span
					className={cn("truncate text-[13px]", !message.seen && "font-medium")}
				>
					{message.subject || t({ message: "(no subject)" })}
				</span>
				{account && (
					<span className="flex items-center gap-1 truncate text-[11px] text-muted-foreground">
						<MailAccountAvatar
							email={account.email}
							name={account.name}
							avatar={account.avatar}
							className="size-3.5 text-[6px]"
						/>
						<span className="truncate">{account.email}</span>
					</span>
				)}
			</button>
		</li>
	);
}
