import { Trans, useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { Switch } from "@organon/ui/switch";
import { useState } from "react";
import { LuPlus } from "react-icons/lu";
import { MailAccountDialog } from "renderer/components/MailAccountDialog";
import { useMailSettings } from "renderer/hooks/useMailSettings";
import { HighlightText } from "renderer/routes/_authenticated/settings/components/HighlightText";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";
import {
	isItemVisible,
	SETTING_ITEM_ID,
	type SettingItemId,
} from "../../../utils/settings-search";
import { MailAccountRow } from "./components/MailAccountRow";

export function MailSettings({
	visibleItems,
}: {
	visibleItems?: SettingItemId[] | null;
}) {
	const { t } = useLingui();
	const searchQuery = useSettingsSearchQuery();
	const { settings, setPreference } = useMailSettings();
	const [isAdding, setIsAdding] = useState(false);
	const show = (id: SettingItemId) => isItemVisible(id, visibleItems);

	const toggle = (
		id: string,
		label: string,
		checked: boolean,
		onChange: (value: boolean) => void,
		disabled = false,
	) => (
		<div className="flex items-center justify-between gap-4">
			<label htmlFor={id} className="text-sm">
				<HighlightText text={label} query={searchQuery} />
			</label>
			<Switch
				id={id}
				checked={checked}
				disabled={disabled}
				onCheckedChange={onChange}
			/>
		</div>
	);

	return (
		<div className="p-6 max-w-4xl w-full">
			<div className="mb-8">
				<h2 className="text-xl font-semibold">
					<Trans>Mail</Trans>
				</h2>
				<p className="text-sm text-muted-foreground mt-1">
					<Trans>
						Email over IMAP and SMTP. Gmail and Yahoo need an app password;
						email on your own domain uses its usual password.
					</Trans>
				</p>
			</div>
			<div className="space-y-8">
				{show(SETTING_ITEM_ID.MAIL_ACCOUNTS) && (
					<div className="space-y-3">
						<h3 className="text-sm font-medium">
							<HighlightText
								text={t({ message: "Email accounts" })}
								query={searchQuery}
							/>
						</h3>
						{settings.accounts.map((account) => (
							<MailAccountRow key={account.id} account={account} />
						))}
						<Button
							size="sm"
							variant="outline"
							className="gap-1.5"
							onClick={() => setIsAdding(true)}
						>
							<LuPlus className="size-3.5" />
							<Trans>Add account</Trans>
						</Button>
					</div>
				)}
				{show(SETTING_ITEM_ID.MAIL_NOTIFICATIONS) && (
					<div className="space-y-3">
						{toggle(
							"mail-sidebar",
							t({ message: "Show Mail in the sidebar" }),
							settings.showInSidebar,
							(showInSidebar) => setPreference({ showInSidebar }),
						)}
						{toggle(
							"mail-notifications",
							t({ message: "New mail notifications" }),
							settings.notifications,
							(notifications) => setPreference({ notifications }),
						)}
						{toggle(
							"mail-sound",
							t({ message: "Notification sound" }),
							settings.sound,
							(sound) => setPreference({ sound }),
							!settings.notifications,
						)}
						{toggle(
							"mail-preview",
							t({ message: "Show sender and subject" }),
							settings.showPreview,
							(showPreview) => setPreference({ showPreview }),
							!settings.notifications,
						)}
					</div>
				)}
				{show(SETTING_ITEM_ID.MAIL_IMAGES) && (
					<div className="space-y-1">
						{toggle(
							"mail-images",
							t({ message: "Load images in emails" }),
							settings.loadRemoteImages,
							(loadRemoteImages) => setPreference({ loadRemoteImages }),
						)}
						<p className="text-xs text-muted-foreground">
							<Trans>
								Off by default: images from the internet can tell the sender
								that you opened their email. You can still show them per email.
							</Trans>
						</p>
					</div>
				)}
			</div>
			<MailAccountDialog open={isAdding} onOpenChange={setIsAdding} />
		</div>
	);
}
