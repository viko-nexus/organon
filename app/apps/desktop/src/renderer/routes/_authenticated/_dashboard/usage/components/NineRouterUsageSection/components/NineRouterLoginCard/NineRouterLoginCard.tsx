import { Trans, useLingui } from "@lingui/react/macro";
import {
	AlertDialog,
	AlertDialogAction,
	AlertDialogCancel,
	AlertDialogContent,
	AlertDialogDescription,
	AlertDialogFooter,
	AlertDialogHeader,
	AlertDialogTitle,
} from "@organon/ui/alert-dialog";
import { Button } from "@organon/ui/button";
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuItem,
	DropdownMenuTrigger,
} from "@organon/ui/dropdown-menu";
import { useState } from "react";
import { LuEllipsis } from "react-icons/lu";

/**
 * Organon's own sign-in to the 9Router server, as a card with the same
 * actions as the other providers: Switch sign-in and Remove (sign out).
 */
export function NineRouterLoginCard({
	serverUrl,
	method,
	onSwitchSignIn,
	onRemove,
	removing,
}: {
	serverUrl: string;
	method: "sso" | "password";
	onSwitchSignIn: () => void;
	onRemove: () => void;
	removing: boolean;
}) {
	const { t } = useLingui();
	const [confirming, setConfirming] = useState(false);
	return (
		<div className="flex items-center gap-1.5 rounded-lg border px-3 py-2">
			<span className="truncate text-xs font-medium">
				{new URL(serverUrl).host}
			</span>
			<span className="rounded bg-muted px-1 text-[9px] font-medium uppercase tracking-wide text-muted-foreground">
				{method === "sso" ? <Trans>SSO</Trans> : <Trans>Password</Trans>}
			</span>
			<span className="ml-auto shrink-0 text-[10px] text-muted-foreground">
				<Trans>Organon's sign-in</Trans>
			</span>
			<DropdownMenu modal={false}>
				<DropdownMenuTrigger asChild>
					<Button
						variant="ghost"
						size="icon"
						className="size-4 shrink-0 self-center text-muted-foreground"
						aria-label={t({ message: "Account actions" })}
					>
						<LuEllipsis className="size-3" />
					</Button>
				</DropdownMenuTrigger>
				<DropdownMenuContent align="end">
					<DropdownMenuItem onClick={onSwitchSignIn}>
						<Trans>Switch sign-in…</Trans>
					</DropdownMenuItem>
					<DropdownMenuItem
						variant="destructive"
						onClick={() => setConfirming(true)}
					>
						<Trans>Remove…</Trans>
					</DropdownMenuItem>
				</DropdownMenuContent>
			</DropdownMenu>
			<AlertDialog open={confirming} onOpenChange={setConfirming}>
				<AlertDialogContent>
					<AlertDialogHeader>
						<AlertDialogTitle>
							<Trans>Sign out of {serverUrl}?</Trans>
						</AlertDialogTitle>
						<AlertDialogDescription>
							<Trans>
								Organon forgets its sign-in and saved password for this 9Router.
								The accounts in 9Router are not changed.
							</Trans>
						</AlertDialogDescription>
					</AlertDialogHeader>
					<AlertDialogFooter>
						<AlertDialogCancel>
							<Trans>Cancel</Trans>
						</AlertDialogCancel>
						<AlertDialogAction
							disabled={removing}
							onClick={() => {
								onRemove();
								setConfirming(false);
							}}
						>
							<Trans>Sign out</Trans>
						</AlertDialogAction>
					</AlertDialogFooter>
				</AlertDialogContent>
			</AlertDialog>
		</div>
	);
}
