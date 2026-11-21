import { cn } from "@organon/ui/utils";
import { avatarHue, mailInitials } from "shared/mail/avatar";

/** The account's chosen photo, or its initials on a colour of its own. */
export function MailAccountAvatar({
	email,
	name,
	avatar,
	className,
}: {
	email: string;
	name: string;
	avatar: string | null;
	className?: string;
}) {
	if (avatar) {
		return (
			<img
				src={avatar}
				alt=""
				draggable={false}
				className={cn("shrink-0 rounded-full object-cover", className)}
			/>
		);
	}
	return (
		<span
			aria-hidden="true"
			style={{ backgroundColor: `hsl(${avatarHue(email)} 55% 45%)` }}
			className={cn(
				"flex shrink-0 items-center justify-center rounded-full text-[10px] font-semibold text-white",
				className,
			)}
		>
			{mailInitials(name, email)}
		</span>
	);
}
