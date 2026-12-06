import { Trans } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { useEffect, useMemo, useRef, useState } from "react";
import { useMailSettings } from "renderer/hooks/useMailSettings";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { isWebLink } from "shared/link-browser";
import { MAIL_BODY_FRAME_NAME } from "shared/mail/frame";
import { prepareMailHtml, textToMailHtml } from "../../utils/prepareMailHtml";

const OPENABLE = /^(https?:|mailto:)/i;

/** Shows mail HTML in a frame that runs no scripts and loads nothing remote unless allowed. */
export function MailBody({
	html,
	text,
	allowRemoteImages,
}: {
	html: string | null;
	text: string;
	allowRemoteImages: boolean;
}) {
	const [showImages, setShowImages] = useState(false);
	const { setPreference } = useMailSettings();
	const frameRef = useRef<HTMLIFrameElement>(null);
	const openUrl = electronTrpc.external.openUrl.useMutation();
	const openLink = electronTrpc.linkBrowser.open.useMutation();
	const { srcdoc, hasRemoteImages } = useMemo(
		() =>
			prepareMailHtml(html ?? textToMailHtml(text), {
				allowRemoteImages: allowRemoteImages || showImages,
			}),
		[html, text, allowRemoteImages, showImages],
	);

	useEffect(() => {
		const frame = frameRef.current;
		if (!frame) return;
		const onLoad = () => {
			frame.contentDocument?.addEventListener("click", (event) => {
				const link = (event.target as Element | null)?.closest?.("a[href]");
				if (!link) return;
				event.preventDefault();
				const href = link.getAttribute("href") ?? "";
				if (isWebLink(href)) openLink.mutate({ url: href, source: "mail" });
				else if (OPENABLE.test(href)) openUrl.mutate(href);
			});
		};
		frame.addEventListener("load", onLoad);
		return () => frame.removeEventListener("load", onLoad);
	}, [openUrl, openLink]);

	return (
		<div className="flex min-h-0 flex-1 flex-col">
			{hasRemoteImages && !allowRemoteImages && !showImages && (
				<div className="flex items-center justify-between gap-3 border-b border-border bg-muted/40 px-4 py-2 text-xs text-muted-foreground">
					<Trans>
						Images from the internet are hidden, so the sender cannot see that
						you opened this.
					</Trans>
					<div className="flex shrink-0 gap-1.5">
						<Button
							size="sm"
							variant="outline"
							onClick={() => setShowImages(true)}
						>
							<Trans>Show images</Trans>
						</Button>
						<Button
							size="sm"
							variant="outline"
							onClick={() => setPreference({ loadRemoteImages: true })}
						>
							<Trans>Always show images</Trans>
						</Button>
					</div>
				</div>
			)}
			<iframe
				ref={frameRef}
				title="mail"
				name={MAIL_BODY_FRAME_NAME}
				sandbox="allow-same-origin"
				srcDoc={srcdoc}
				// prefers-color-scheme inside the frame follows this element's scheme, not the
				// mail's own; light keeps a mail's dark-mode CSS off this white page.
				className="min-h-0 w-full flex-1 bg-white scheme-light"
			/>
		</div>
	);
}
