import type { ChatHost } from "@organon/chat-ui/ChatHost";
import { useRouter } from "@tanstack/react-router";

/** Opens Settings › Providers; does nothing where no router is mounted. */
export const useOpenProviderSettings: ChatHost["useOpenProviderSettings"] =
	() => {
		const router = useRouter({ warn: false });
		return () => void router?.navigate({ to: "/settings/providers" });
	};
