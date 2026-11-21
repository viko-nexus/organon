import { Trans, useLingui } from "@lingui/react/macro";
import { errorMessage } from "@organon/i18n/errors";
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
import { useEffect, useState } from "react";
import { electronTrpc } from "renderer/lib/electron-trpc";

/** Where the 9Router dashboard is, and its login password. */
export function NineRouterServerDialog({
	open,
	onOpenChange,
	server,
	agentUrl,
}: {
	open: boolean;
	onOpenChange: (open: boolean) => void;
	server: { url: string; hasPassword: boolean } | undefined;
	/** The 9Router agent's address; saving it keeps Usage following the agent. */
	agentUrl: string | null;
}) {
	const { t } = useLingui();
	const utils = electronTrpc.useUtils();
	const [url, setUrl] = useState("");
	const [password, setPassword] = useState("");
	const setServer = electronTrpc.nineRouter.setServer.useMutation({
		onSuccess: () => {
			void utils.nineRouter.server.invalidate();
			void utils.nineRouter.usage.invalidate();
			onOpenChange(false);
		},
	});

	const resetSave = setServer.reset;
	useEffect(() => {
		if (!open) return;
		setUrl(server?.url ?? "");
		setPassword("");
		resetSave();
	}, [open, server?.url, resetSave]);

	const keepsPassword = server?.hasPassword && url.trim() === server.url;

	return (
		<Dialog open={open} onOpenChange={onOpenChange}>
			<DialogContent className="sm:max-w-md">
				<form
					className="flex flex-col gap-4"
					onSubmit={(event) => {
						event.preventDefault();
						setServer.mutate({ url, password, agentUrl });
					}}
				>
					<DialogHeader>
						<DialogTitle>
							<Trans>9Router server</Trans>
						</DialogTitle>
						<DialogDescription>
							<Trans>
								Organon logs in to this 9Router's dashboard to read the quota of
								the accounts in it. The password is kept in this Mac's keychain
								and sent only to this address.
							</Trans>
						</DialogDescription>
					</DialogHeader>
					<div className="flex flex-col gap-1.5">
						<Label htmlFor="nine-router-url">
							<Trans>Address</Trans>
						</Label>
						<Input
							id="nine-router-url"
							value={url}
							placeholder="https://9router.example.com"
							autoComplete="off"
							spellCheck={false}
							onChange={(event) => setUrl(event.target.value)}
						/>
					</div>
					<div className="flex flex-col gap-1.5">
						<Label htmlFor="nine-router-password">
							<Trans>Dashboard password</Trans>
						</Label>
						<Input
							id="nine-router-password"
							type="password"
							value={password}
							autoComplete="off"
							placeholder={
								keepsPassword
									? t({ message: "Saved, leave empty to keep" })
									: ""
							}
							onChange={(event) => setPassword(event.target.value)}
						/>
					</div>
					{setServer.error && (
						<p className="text-xs text-destructive">
							{errorMessage(setServer.error)}
						</p>
					)}
					<DialogFooter>
						<Button
							type="button"
							variant="ghost"
							onClick={() => onOpenChange(false)}
						>
							<Trans>Cancel</Trans>
						</Button>
						<Button type="submit" disabled={setServer.isPending || !url.trim()}>
							<Trans>Save</Trans>
						</Button>
					</DialogFooter>
				</form>
			</DialogContent>
		</Dialog>
	);
}
