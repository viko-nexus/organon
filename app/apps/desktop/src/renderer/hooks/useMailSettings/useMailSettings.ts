import { useCallback } from "react";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { DEFAULT_MAIL_SETTINGS, type MailSettings } from "shared/mail/settings";

type Preferences = Omit<MailSettings, "accounts">;

export function useMailSettings() {
	const utils = electronTrpc.useUtils();
	const { data } = electronTrpc.mail.getSettings.useQuery(undefined, {
		staleTime: Number.POSITIVE_INFINITY,
	});
	const { mutate } = electronTrpc.mail.setPreferences.useMutation({
		onSuccess: (saved) => utils.mail.getSettings.setData(undefined, saved),
		onError: () => utils.mail.getSettings.invalidate(),
	});
	const settings = data ?? DEFAULT_MAIL_SETTINGS;

	const setPreference = useCallback(
		(changes: Partial<Preferences>) => {
			const current = utils.mail.getSettings.getData() ?? DEFAULT_MAIL_SETTINGS;
			const next = { ...current, ...changes };
			utils.mail.getSettings.setData(undefined, next);
			mutate({
				showInSidebar: next.showInSidebar,
				notifications: next.notifications,
				sound: next.sound,
				showPreview: next.showPreview,
				loadRemoteImages: next.loadRemoteImages,
			});
		},
		[mutate, utils],
	);

	return { settings, isLoaded: data !== undefined, setPreference };
}
