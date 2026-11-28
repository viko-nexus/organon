import { Trans, useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { LuPencil, LuRotateCw } from "react-icons/lu";
import { MailAccountDialog } from "renderer/components/MailAccountDialog";
import { useMailAvatars } from "renderer/hooks/useMailAvatars";
import { useMailSettings } from "renderer/hooks/useMailSettings";
import { useMailUnread } from "renderer/hooks/useMailUnread";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { PageHeader } from "renderer/routes/_authenticated/_dashboard/components/PageHeader";
import { LaptopPanel } from "renderer/routes/_authenticated/components/LaptopPanel";
import { LaptopPanelToggle } from "renderer/routes/_authenticated/components/LaptopPanelToggle";
import { LinkBrowserPanel } from "renderer/routes/_authenticated/components/LinkBrowserPanel";
import { LinkTabsBar } from "renderer/routes/_authenticated/components/LinkTabsBar";
import { LinkTabsView } from "renderer/routes/_authenticated/components/LinkTabsView";
import { ResizablePanel } from "renderer/screens/main/components/ResizablePanel";
import { EMPTY_DRAFT, useMailUiStore } from "renderer/stores/mail-ui";
import {
	MAIL_FOLDERS_WIDTH,
	MAIL_LIST_WIDTH,
	useMailLayoutStore,
} from "../../stores/mailLayoutStore";
import { MailAccountStrip } from "../MailAccountStrip";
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
	const avatars = useMailAvatars(accounts);
	const unread = useMailUnread();
	const problems = useMailUiStore((state) => state.errors);
	const foldersWidth = useMailLayoutStore((state) => state.foldersWidth);
	const listWidth = useMailLayoutStore((state) => state.listWidth);
	const setFoldersWidth = useMailLayoutStore((state) => state.setFoldersWidth);
	const setListWidth = useMailLayoutStore((state) => state.setListWidth);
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
					<LinkTabsBar
						source="mail"
						home={
							<span className="text-sm font-medium">
								<Trans>Mail</Trans>
							</span>
						}
					/>
				}
				end={
					<div className="flex items-center gap-1">
						{accounts.length > 0 && (
							<>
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
							</>
						)}
						<LaptopPanelToggle />
					</div>
				}
			/>
			<div className="flex min-h-0 flex-1">
				<div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
					{!isLoaded ? null : accounts.length === 0 ? (
						<MailEmptyState onAdd={() => setIsAdding(true)} />
					) : (
						<div className="flex min-h-0 flex-1 border-t border-border">
							<MailAccountStrip
								accounts={accounts}
								avatars={avatars}
								unread={unread}
								problems={problems}
								selectedAccountId={knownAccount}
								onSelect={(nextAccount) => selectBox(nextAccount, "INBOX")}
								onAdd={() => setIsAdding(true)}
								onSettings={() => void navigate({ to: "/settings/mail" })}
							/>
							<ResizablePanel
								width={foldersWidth}
								onWidthChange={setFoldersWidth}
								minWidth={MAIL_FOLDERS_WIDTH.min}
								maxWidth={MAIL_FOLDERS_WIDTH.max}
								handleSide="right"
								onDoubleClickHandle={() =>
									setFoldersWidth(MAIL_FOLDERS_WIDTH.default)
								}
								className="border-r border-border"
							>
								<MailFolderList
									accounts={accounts}
									selected={{ accountId: knownAccount, folder }}
									onSelect={selectBox}
								/>
							</ResizablePanel>
							<ResizablePanel
								width={listWidth}
								onWidthChange={setListWidth}
								minWidth={MAIL_LIST_WIDTH.min}
								maxWidth={MAIL_LIST_WIDTH.max}
								handleSide="right"
								onDoubleClickHandle={() =>
									setListWidth(MAIL_LIST_WIDTH.default)
								}
								className="border-r border-border"
							>
								<MailMessageList
									key={`${knownAccount ?? "all"}:${folder}`}
									accounts={accounts}
									accountId={knownAccount}
									folder={knownAccount ? folder : "INBOX"}
								/>
							</ResizablePanel>
							<MailReader accounts={accounts} />
							<LinkBrowserPanel />
						</div>
					)}
					<LinkTabsView source="mail" />
				</div>
				<LaptopPanel />
			</div>
			<MailComposeDialog accounts={accounts} />
			<MailAccountDialog open={isAdding} onOpenChange={setIsAdding} />
		</div>
	);
}
