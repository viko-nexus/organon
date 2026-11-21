import { Trans, useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from "@organon/ui/dialog";
import { Input } from "@organon/ui/input";
import { Label } from "@organon/ui/label";
import { Switch } from "@organon/ui/switch";
import { useRef, useState } from "react";
import { PasswordInput } from "renderer/components/PasswordInput";
import { electronTrpc } from "renderer/lib/electron-trpc";
import type { MailProviderId, MailServer } from "shared/mail/providers";
import { isEmailAddress } from "shared/mail/settings";
import { mailFailureText } from "./mailFailureText";

interface Detected {
	provider: Exclude<MailProviderId, "custom">;
	name: string;
	needsAppPassword: boolean;
	helpUrl: string;
	appPasswordLength: number | null;
}

const EMPTY_SERVER: MailServer = { host: "", port: 993, secure: true };

export function MailAccountDialog({
	open,
	onOpenChange,
	onAdded,
}: {
	open: boolean;
	onOpenChange: (open: boolean) => void;
	onAdded?: (accountId: string) => void;
}) {
	const { t } = useLingui();
	const utils = electronTrpc.useUtils();
	const [email, setEmail] = useState("");
	const emailRef = useRef("");
	emailRef.current = email.trim();
	const [password, setPassword] = useState("");
	const [name, setName] = useState("");
	const [username, setUsername] = useState("");
	const [detected, setDetected] = useState<Detected | null>(null);
	const [manual, setManual] = useState(false);
	const [imap, setImap] = useState<MailServer>(EMPTY_SERVER);
	const [smtp, setSmtp] = useState<MailServer>({ ...EMPTY_SERVER, port: 465 });
	const [error, setError] = useState<string | null>(null);
	const openUrl = electronTrpc.external.openUrl.useMutation();
	const detect = electronTrpc.mail.detect.useMutation({
		onSuccess: (result, variables) => {
			if (variables.email !== emailRef.current) return;
			if (result) {
				setDetected(result);
				setImap(result.imap);
				setSmtp(result.smtp);
				setManual(false);
			} else {
				setDetected(null);
				setImap(EMPTY_SERVER);
				setSmtp({ ...EMPTY_SERVER, port: 465 });
				setManual(true);
			}
		},
	});
	const add = electronTrpc.mail.addAccount.useMutation({
		onSuccess: (result) => {
			if (!result.ok) {
				setError(
					mailFailureText(result, {
						refused: detected?.needsAppPassword
							? t({
									message:
										"The server refused the password. This provider needs an app password, not your usual password.",
								})
							: t({ message: "The server refused the email or password." }),
						unreachable: t({ message: "Could not reach the mail server." }),
					}),
				);
				return;
			}
			void utils.mail.getSettings.invalidate();
			onAdded?.(result.value.id);
			reset();
			onOpenChange(false);
		},
		onError: (failure) => setError(failure.message),
	});

	const reset = () => {
		setEmail("");
		setPassword("");
		setName("");
		setUsername("");
		setDetected(null);
		setManual(false);
		setImap(EMPTY_SERVER);
		setSmtp({ ...EMPTY_SERVER, port: 465 });
		setError(null);
	};

	const providerName = detected?.name ?? null;
	const appPasswordLength = detected?.appPasswordLength ?? null;

	const lookUp = () => {
		const value = email.trim();
		if (isEmailAddress(value)) detect.mutate({ email: value });
	};

	const canAdd =
		isEmailAddress(email.trim()) &&
		password.length > 0 &&
		imap.host.trim() !== "" &&
		smtp.host.trim() !== "" &&
		!add.isPending;

	const submit = () => {
		setError(null);
		add.mutate({
			email: email.trim(),
			password,
			name: name.trim(),
			username: username.trim() || email.trim(),
			provider: detected?.provider ?? "custom",
			imap: { ...imap, host: imap.host.trim() },
			smtp: { ...smtp, host: smtp.host.trim() },
		});
	};

	const serverFields = (
		label: string,
		server: MailServer,
		onChange: (server: MailServer) => void,
	) => (
		<div className="grid grid-cols-[1fr_80px_auto] items-center gap-2">
			<Input
				aria-label={t({ message: `${label} server` })}
				placeholder={label === "IMAP" ? "imap.example.com" : "smtp.example.com"}
				value={server.host}
				onChange={(event) => onChange({ ...server, host: event.target.value })}
			/>
			<Input
				aria-label={t({ message: `${label} port` })}
				type="number"
				value={server.port}
				onChange={(event) =>
					onChange({ ...server, port: Number(event.target.value) || 0 })
				}
			/>
			<div className="flex items-center gap-1.5 text-xs text-muted-foreground">
				<Switch
					aria-label={t({ message: `${label} uses SSL` })}
					checked={server.secure}
					onCheckedChange={(secure) => onChange({ ...server, secure })}
				/>
				SSL
			</div>
		</div>
	);

	return (
		<Dialog
			open={open}
			onOpenChange={(next) => {
				if (!next) reset();
				onOpenChange(next);
			}}
		>
			<DialogContent className="sm:max-w-md">
				<DialogHeader>
					<DialogTitle>
						<Trans>Add an email account</Trans>
					</DialogTitle>
					<DialogDescription>
						<Trans>
							Gmail, Yahoo and email on your own domain work with your email
							address and a password.
						</Trans>
					</DialogDescription>
				</DialogHeader>
				<div className="space-y-3">
					<div className="space-y-1.5">
						<Label htmlFor="mail-email">
							<Trans>Email address</Trans>
						</Label>
						<Input
							id="mail-email"
							type="email"
							autoComplete="off"
							value={email}
							onChange={(event) => setEmail(event.target.value)}
							onBlur={lookUp}
						/>
					</div>
					{detected && providerName && (
						<p className="text-xs text-muted-foreground">
							{detected.needsAppPassword ? (
								<Trans>
									{providerName} needs an app password, not your usual password.{" "}
									<button
										type="button"
										className="underline"
										onClick={() => openUrl.mutate(detected.helpUrl)}
									>
										How to make one
									</button>
								</Trans>
							) : (
								<Trans>Found {providerName}.</Trans>
							)}
						</p>
					)}
					<div className="space-y-1.5">
						<Label htmlFor="mail-password">
							{detected?.needsAppPassword ? (
								<Trans>App password</Trans>
							) : (
								<Trans>Password</Trans>
							)}
						</Label>
						<PasswordInput
							id="mail-password"
							value={password}
							onChange={(event) => setPassword(event.target.value)}
						/>
						{detected?.needsAppPassword && (
							<p className="text-xs text-muted-foreground">
								{appPasswordLength
									? t({
											message: `${appPasswordLength} characters. Spaces do not matter.`,
										})
									: t({ message: "Spaces do not matter." })}
							</p>
						)}
					</div>
					<div className="space-y-1.5">
						<Label htmlFor="mail-name">
							<Trans>Your name (optional)</Trans>
						</Label>
						<Input
							id="mail-name"
							value={name}
							onChange={(event) => setName(event.target.value)}
						/>
					</div>
					{manual ? (
						<div className="space-y-2">
							<p className="text-xs text-muted-foreground">
								<Trans>
									Enter the servers from your email provider's settings page.
								</Trans>
							</p>
							<Input
								aria-label={t({ message: "Sign-in name" })}
								placeholder={t({
									message: "Sign-in name, if it is not the email address",
								})}
								value={username}
								onChange={(event) => setUsername(event.target.value)}
							/>
							{serverFields("IMAP", imap, setImap)}
							{serverFields("SMTP", smtp, setSmtp)}
						</div>
					) : (
						detected && (
							<button
								type="button"
								className="text-xs text-muted-foreground underline"
								onClick={() => setManual(true)}
							>
								<Trans>Change servers</Trans>
							</button>
						)
					)}
					{error && (
						<p className="whitespace-pre-wrap text-xs text-destructive">
							{error}
						</p>
					)}
				</div>
				<DialogFooter>
					<Button
						variant="outline"
						onClick={() => {
							reset();
							onOpenChange(false);
						}}
					>
						<Trans>Cancel</Trans>
					</Button>
					<Button disabled={!canAdd} onClick={submit}>
						{add.isPending ? (
							<Trans>Checking…</Trans>
						) : (
							<Trans>Add account</Trans>
						)}
					</Button>
				</DialogFooter>
			</DialogContent>
		</Dialog>
	);
}
