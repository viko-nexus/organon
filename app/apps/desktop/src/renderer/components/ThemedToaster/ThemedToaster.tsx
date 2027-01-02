import { Toaster } from "@organon/ui/sonner";
import { useTheme } from "renderer/stores/theme/store";

// Top toasts start below the 44px title bar and a screen's top-right header
// buttons (New Workspace: 8px down, 28px tall), also in a window 600px or narrower
// where sonner uses mobileOffset; bottom toasts keep sonner's defaults.
const TOP_OFFSET_PX = 92;

export function ThemedToaster() {
	const theme = useTheme();
	return (
		<Toaster
			expand
			theme={theme?.type ?? "dark"}
			offset={{ top: TOP_OFFSET_PX }}
			mobileOffset={{ top: TOP_OFFSET_PX }}
		/>
	);
}
