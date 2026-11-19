import { Trans, useLingui } from "@lingui/react/macro";
import { errorMessage } from "@organon/i18n/errors";
import { Button } from "@organon/ui/button";
import { toast } from "@organon/ui/sonner";
import { LuExternalLink, LuEye } from "react-icons/lu";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { isSafeToOpenExternally } from "shared/file-types";

interface DocumentActionsProps {
	filePath: string;
	compact?: boolean;
}

/** Shows a file outside Organon: Quick Look, or the app macOS opens it with. */
export function DocumentActions({
	filePath,
	compact = false,
}: DocumentActionsProps) {
	const { t } = useLingui();
	const showError = (error: unknown) =>
		toast.error(errorMessage(error, t({ message: "Could not open the file" })));
	const quickLook = electronTrpc.documentPreview.quickLook.useMutation({
		onError: showError,
	});
	const openWithDefaultApp =
		electronTrpc.documentPreview.openWithDefaultApp.useMutation({
			onError: showError,
		});
	const variant = compact ? "ghost" : "outline";
	const size = compact ? "xs" : "sm";

	return (
		<div className="flex shrink-0 items-center gap-1.5">
			<Button
				variant={variant}
				size={size}
				onClick={() => quickLook.mutate({ path: filePath })}
			>
				<LuEye />
				<Trans>Quick Look</Trans>
			</Button>
			{isSafeToOpenExternally(filePath) && (
				<Button
					variant={variant}
					size={size}
					onClick={() => openWithDefaultApp.mutate({ path: filePath })}
				>
					<LuExternalLink />
					<Trans>Open in Default App</Trans>
				</Button>
			)}
		</div>
	);
}
