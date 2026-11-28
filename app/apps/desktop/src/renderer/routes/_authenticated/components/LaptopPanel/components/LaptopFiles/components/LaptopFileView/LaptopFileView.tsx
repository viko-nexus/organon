import { Trans, useLingui } from "@lingui/react/macro";
import { errorMessage } from "@organon/i18n/errors";
import { toast } from "@organon/ui/sonner";
import { useMemo } from "react";
import { LuArrowLeft, LuEye, LuSquareArrowOutUpRight } from "react-icons/lu";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { PdfFrame } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/hooks/usePaneRegistry/components/FilePane/components/PdfFrame";
import { LinkIconButton } from "renderer/routes/_authenticated/components/LinkPage/LinkPage";
import {
	getImageMimeType,
	isPdfFile,
	isSafeToOpenExternally,
} from "shared/file-types";

/** Text past this is not read: a long `<pre>` stalls the page. */
const TEXT_SHOWN_BYTES = 1024 * 1024;
/** The most `documentPreview.readFile` sends. */
const MEDIA_MAX_BYTES = 20 * 1024 * 1024;

function decodeBase64(content: string): Uint8Array {
	const binary = atob(content);
	const bytes = new Uint8Array(binary.length);
	for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
	return bytes;
}

/** One file from the laptop: an image, a PDF or text, else Quick Look and its app. */
export function LaptopFileView({
	path,
	onBack,
}: {
	path: string;
	onBack: () => void;
}) {
	const { t } = useLingui();
	const name = path.split("/").pop() ?? path;
	const imageType = getImageMimeType(path);
	const isMedia = imageType !== null || isPdfFile(path);
	const read = electronTrpc.documentPreview.readFile.useQuery(
		{ path, maxBytes: isMedia ? MEDIA_MAX_BYTES : TEXT_SHOWN_BYTES },
		{ gcTime: 0, retry: false },
	);
	const onError = (error: unknown) => toast.error(errorMessage(error));
	const quickLook = electronTrpc.documentPreview.quickLook.useMutation({
		onError,
	});
	const openInApp = electronTrpc.documentPreview.openWithDefaultApp.useMutation(
		{ onError },
	);
	const bytes = useMemo(
		() => (read.data ? decodeBase64(read.data.content) : null),
		[read.data],
	);

	let body: React.ReactNode = null;
	if (read.error) {
		body = (
			<p className="p-3 text-xs text-destructive">{errorMessage(read.error)}</p>
		);
	} else if (bytes && read.data) {
		if (isMedia && read.data.truncated) {
			body = (
				<p className="p-3 text-xs text-muted-foreground">
					<Trans>File is too large to preview</Trans>
				</p>
			);
		} else if (imageType) {
			body = (
				<img
					src={`data:${imageType};base64,${read.data.content}`}
					alt={name}
					className="m-auto max-h-full max-w-full object-contain p-3"
				/>
			);
		} else if (isPdfFile(path)) {
			body = <PdfFrame bytes={bytes} sourceKey={path} title={name} />;
		} else if (!bytes.subarray(0, 8000).includes(0)) {
			body = (
				<>
					{read.data.truncated && (
						<p className="px-3 pt-2 text-xs text-muted-foreground">
							<Trans>File is too large to preview</Trans>
						</p>
					)}
					<pre className="whitespace-pre-wrap break-words p-3 font-mono text-xs">
						{new TextDecoder().decode(bytes)}
					</pre>
				</>
			);
		} else {
			body = (
				<p className="p-3 text-xs text-muted-foreground">
					<Trans>Binary file. Cannot display</Trans>
				</p>
			);
		}
	}

	return (
		<div className="flex h-full min-w-0 flex-col">
			<div className="flex h-10 shrink-0 items-center gap-0.5 border-b border-border px-1.5">
				<LinkIconButton label={t({ message: "Back" })} onClick={onBack}>
					<LuArrowLeft className="size-3.5" />
				</LinkIconButton>
				<span
					className="mx-1 min-w-0 flex-1 truncate text-xs text-muted-foreground"
					title={path}
				>
					{name}
				</span>
				<LinkIconButton
					label={t({ message: "Quick Look" })}
					onClick={() => quickLook.mutate({ path })}
				>
					<LuEye className="size-3.5" />
				</LinkIconButton>
				{isSafeToOpenExternally(path) && (
					<LinkIconButton
						label={t({ message: "Open in app" })}
						onClick={() => openInApp.mutate({ path })}
					>
						<LuSquareArrowOutUpRight className="size-3.5" />
					</LinkIconButton>
				)}
			</div>
			<div className="flex min-h-0 flex-1 flex-col overflow-auto">{body}</div>
		</div>
	);
}
