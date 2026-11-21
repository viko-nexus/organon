import { useLingui } from "@lingui/react/macro";
import { Input } from "@organon/ui/input";
import { cn } from "@organon/ui/utils";
import { type ComponentProps, useState } from "react";
import { LuEye, LuEyeOff } from "react-icons/lu";

/** A password field with a button that shows or hides what was typed. */
export function PasswordInput({
	className,
	...props
}: Omit<ComponentProps<typeof Input>, "type">) {
	const { t } = useLingui();
	const [isVisible, setIsVisible] = useState(false);
	return (
		<div className="relative">
			<Input
				{...props}
				type={isVisible ? "text" : "password"}
				autoComplete="off"
				spellCheck={false}
				className={cn("pr-9", className)}
			/>
			<button
				type="button"
				aria-label={
					isVisible
						? t({ message: "Hide password" })
						: t({ message: "Show password" })
				}
				aria-pressed={isVisible}
				onClick={() => setIsVisible((visible) => !visible)}
				className="absolute inset-y-0 right-0 flex w-9 items-center justify-center text-muted-foreground hover:text-foreground"
			>
				{isVisible ? (
					<LuEyeOff className="size-4" />
				) : (
					<LuEye className="size-4" />
				)}
			</button>
		</div>
	);
}
