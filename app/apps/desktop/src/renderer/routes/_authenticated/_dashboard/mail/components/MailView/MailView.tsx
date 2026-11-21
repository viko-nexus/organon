import { Trans, useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { LuPencil, LuRotateCw } from "react-icons/lu";
import { MailAccountDialog } from "renderer/components/MailAccountDialog";
import { useMailSettings } from "renderer/hooks/useMailSettings";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { PageHeader } from "renderer/routes/_authenticated/_dashboard/components/PageHeader";
import { EMPTY_DRAFT, useMailUiStore } from "renderer/stores/mail-ui";
import { MailComposeDialog } from "../MailComposeDialog";
import { MailEmptyState } from "../MailEmptyState";
import { MailFolderList } from "../MailFolderList";
import { MailMessageList } from "../MailMessageList";
import { MailReader } from "../MailReader";

export function MailView({
	accountId,
	folder,
}: {
	accountId: string | null;
	folder: string;
}) {
	const { t } = useLingui();
	const navigate = useNavigate();
	const utils = electronTrpc.useUtils();
	const { settings, isLoaded } = useMailSettings();
	const [isAdding, setIsAdding] = useState(false);
	const compose = useMailUiStore((state) => state.compose);
	const accounts = settings.accounts;
	const knownAccount = accounts.some((account) => account.id === accountId)
		? accountId
		: null;

	const selectBox = (nextAccount: string | null, nextFolder: string) => {
		useMailUiStore.getState().select(null);
		void navigate({
			to: "/mail",
			search: nextAccount ? { account: nextAccount, folder: nextFolder } : {},
		});
	};

	return (
		<div className="flex h-full min-h-0 min-w-0 flex-1 flex-col bg-background">
			<PageHeader
				start={
					<span className="text-sm font-medium">
						<Trans>Mail</Trans>
					</span>
				}
				end={
					accounts.length > 0 && (
						<div className="flex items-center gap-1">
							<Button
								size="sm"
								variant="ghost"
								aria-label={t({ message: "Refresh" })}
								onClick={() => {
									void utils.mail.messages.invalidate();
									void utils.mail.folders.invalidate();
								}}
							>
								<LuRotateCw className="size-3.5" />
							</Button>
							<Button
								size="sm"
								onClick={() =>
									compose({
										...EMPTY_DRAFT,
										accountId: knownAccount ?? accounts[0]?.id ?? null,
									})
								}
							>
								<LuPencil className="size-3.5" />
								<Trans>New email</Trans>
							</Button>
						</div>
					)
				}
			/>
			{!isLoaded ? null : accounts.length === 0 ? (
				<MailEmptyState onAdd={() => setIsAdding(true)} />
			) : (
				<div className="flex min-h-0 flex-1 border-t border-border">
					<MailFolderList
						accounts={accounts}
						selected={{ accountId: knownAccount, folder }}
						onSelect={selectBox}
					/>
					<MailMessageList
						key={`${knownAccount ?? "all"}:${folder}`}
						accounts={accounts}
						accountId={knownAccount}
						folder={knownAccount ? folder : "INBOX"}
					/>
					<MailReader accounts={accounts} />
				</div>
			)}
			<MailComposeDialog accounts={accounts} />
			<MailAccountDialog open={isAdding} onOpenChange={setIsAdding} />
		</div>
	);
}
