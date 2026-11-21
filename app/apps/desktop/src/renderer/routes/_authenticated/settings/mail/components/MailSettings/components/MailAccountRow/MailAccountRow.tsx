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
	AlertDialogTrigger,
} from "@organon/ui/alert-dialog";
import { Button } from "@organon/ui/button";
import { Input } from "@organon/ui/input";
import { useEffect, useState } from "react";
import { mailFailureText } from "renderer/components/MailAccountDialog";
import { PasswordInput } from "renderer/components/PasswordInput";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { useMailUiStore } from "renderer/stores/mail-ui";
import { MAIL_PROVIDERS } from "shared/mail/providers";
import type { MailAccount } from "shared/mail/settings";

export function MailAccountRow({ account }: { account: MailAccount }) {
	const { t } = useLingui();
	const utils = electronTrpc.useUtils();
	const error = useMailUiStore((state) => state.errors[account.id] ?? null);
	const [name, setName] = useState(account.name);
	const [password, setPassword] = useState("");
	const [isChanging, setIsChanging] = useState(false);
	const [passwordError, setPasswordError] = useState<string | null>(null);
	useEffect(() => setName(account.name), [account.name]);
	const update = electronTrpc.mail.updateAccount.useMutation({
		onSuccess: (result) => {
			if (!result.ok) {
				setPasswordError(
					mailFailureText(result, {
						refused: t({ message: "The server refused this password." }),
						unreachable: t({ message: "Could not reach the mail server." }),
					}),
				);
				return;
			}
			void utils.mail.getSettings.invalidate();
			setIsChanging(false);
			setPassword("");
			setPasswordError(null);
		},
		onError: (failure) => setPasswordError(failure.message),
	});
	const remove = electronTrpc.mail.removeAccount.useMutation({
		onSuccess: () => void utils.mail.getSettings.invalidate(),
	});
	const email = account.email;
	const provider =
		account.provider === "custom" ? null : MAIL_PROVIDERS[account.provider];

	return (
		<div className="space-y-3 rounded-lg border border-border px-3 py-3">
			<div className="flex items-center gap-3">
				<div className="min-w-0 flex-1">
					<div className="truncate text-sm font-medium">{account.email}</div>
					<div className="truncate text-xs text-muted-foreground">
						{provider?.name ?? `${account.imap.host}:${account.imap.port}`}
						{error && <span className="text-amber-600"> · {error}</span>}
					</div>
				</div>
				<Input
					aria-label={t({ message: `Sender name for ${email}` })}
					placeholder={t({ message: "Sender name" })}
					className="h-8 w-[180px]"
					value={name}
					onChange={(event) => setName(event.target.value)}
					onBlur={() => {
						if (name.trim() !== account.name) {
							update.mutate({ id: account.id, name: name.trim() });
						}
					}}
				/>
			</div>
			{isChanging ? (
				<div className="flex items-center gap-2">
					<PasswordInput
						aria-label={t({ message: "New password" })}
						placeholder={
							provider?.needsAppPassword
								? t({ message: "New app password" })
								: t({ message: "New password" })
						}
						className="h-8"
						value={password}
						onChange={(event) => setPassword(event.target.value)}
					/>
					<Button
						size="sm"
						disabled={!password || update.isPending}
						onClick={() =>
							update.mutate({ id: account.id, name: account.name, password })
						}
					>
						{update.isPending ? <Trans>Checking…</Trans> : <Trans>Save</Trans>}
					</Button>
					<Button
						size="sm"
						variant="outline"
						onClick={() => setIsChanging(false)}
					>
						<Trans>Cancel</Trans>
					</Button>
				</div>
			) : (
				<div className="flex justify-end gap-2">
					<Button
						size="sm"
						variant="outline"
						onClick={() => setIsChanging(true)}
					>
						<Trans>Change password</Trans>
					</Button>
					<AlertDialog>
						<AlertDialogTrigger asChild>
							<Button size="sm" variant="outline">
								<Trans>Remove</Trans>
							</Button>
						</AlertDialogTrigger>
						<AlertDialogContent>
							<AlertDialogHeader>
								<AlertDialogTitle>
									<Trans>Remove {email}?</Trans>
								</AlertDialogTitle>
								<AlertDialogDescription>
									<Trans>
										Organon forgets this account and its saved password. Your
										email stays on the server.
									</Trans>
								</AlertDialogDescription>
							</AlertDialogHeader>
							<AlertDialogFooter>
								<AlertDialogCancel>
									<Trans>Cancel</Trans>
								</AlertDialogCancel>
								<AlertDialogAction
									onClick={() => remove.mutate({ id: account.id })}
								>
									<Trans>Remove</Trans>
								</AlertDialogAction>
							</AlertDialogFooter>
						</AlertDialogContent>
					</AlertDialog>
				</div>
			)}
			{passwordError && (
				<p className="text-xs text-destructive">{passwordError}</p>
			)}
		</div>
	);
}
