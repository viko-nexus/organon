import { Trans } from "@lingui/react/macro";
import {
	isItemVisible,
	SETTING_ITEM_ID,
	type SettingItemId,
} from "../../../utils/settings-search";
import { KeepAwakeSwitch } from "./components/KeepAwakeSwitch";
import { RemoteAccessNetwork } from "./components/RemoteAccessNetwork";
import { ScreenSharingStatus } from "./components/ScreenSharingStatus";

interface SecuritySettingsProps {
	visibleItems?: SettingItemId[] | null;
}

export function SecuritySettings({ visibleItems }: SecuritySettingsProps) {
	const show = (id: SettingItemId) => isItemVisible(id, visibleItems);

	return (
		<div className="p-6 max-w-4xl w-full">
			<div className="mb-8">
				<h2 className="text-xl font-semibold">
					<Trans>Remote Access</Trans>
				</h2>
				<p className="text-sm text-muted-foreground mt-1">
					<Trans>
						Reach this Mac from another computer with Screen Sharing over a
						private network. Nothing is opened to the Internet.
					</Trans>
				</p>
			</div>

			<div className="space-y-8">
				{show(SETTING_ITEM_ID.REMOTE_ACCESS_NETWORK) && <RemoteAccessNetwork />}
				{show(SETTING_ITEM_ID.REMOTE_ACCESS_SCREEN_SHARING) && (
					<ScreenSharingStatus />
				)}
				{show(SETTING_ITEM_ID.REMOTE_ACCESS_KEEP_AWAKE) && <KeepAwakeSwitch />}
			</div>
		</div>
	);
}
