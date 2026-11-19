import { Trans, useLingui } from "@lingui/react/macro";
import { errorMessage } from "@organon/i18n/errors";
import { Button } from "@organon/ui/button";
import { toast } from "@organon/ui/sonner";
import { useMemo } from "react";
import { LuPencil } from "react-icons/lu";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { getBaseName } from "renderer/lib/pathBasename";
import { decodeBase64 } from "renderer/routes/_authenticated/_dashboard/v2-workspace/$workspaceId/state/fileDocumentStore";
import { DocumentActions } from "../../../components/DocumentActions";
import { DocumentFallback } from "../../../components/DocumentFallback";
import { LoadingState } from "../../../components/LoadingState";
import { PdfFrame } from "../../../components/PdfFrame";
import type { ViewProps } from "../../types";

/** Office documents, converted to PDF by LibreOffice on this machine. */
export function OfficePdfView({ document, filePath }: ViewProps) {
	// A file over the preview cap has no revision; the document version
	// still changes when it reloads, so the PDF follows edits.
	const revision =
		"revision" in document.content
			? document.content.revision
			: `version-${document.getVersion()}`;
	const status = electronTrpc.documentPreview.status.useQuery(undefined, {
		staleTime: 30_000,
	});
	const converterAvailable = status.data?.converterAvailable === true;
	const { t } = useLingui();
	// LibreOffice saves to the same file; the preview reconverts on its own.
	const openInLibreOffice =
		electronTrpc.documentPreview.openInLibreOffice.useMutation({
			onError: (error) =>
				toast.error(
					errorMessage(error, t({ message: "Could not open LibreOffice" })),
				),
		});
	const pdf = electronTrpc.documentPreview.toPdf.useQuery(
		{ path: filePath, revision },
		{
			enabled: converterAvailable,
			retry: false,
			staleTime: Number.POSITIVE_INFINITY,
			gcTime: 60_000,
			refetchOnWindowFocus: false,
		},
	);
	const bytes = useMemo(
		() => (pdf.data ? decodeBase64(pdf.data.pdf) : null),
		[pdf.data],
	);

	if (status.isPending) return <LoadingState />;
	if (status.isError) {
		return (
			<DocumentFallback
				filePath={filePath}
				message={
					<Trans>Could not check whether LibreOffice is installed.</Trans>
				}
				detail={status.error.message}
				onRetry={() => void status.refetch()}
			/>
		);
	}
	if (!converterAvailable) {
		return (
			<DocumentFallback
				filePath={filePath}
				message={
					<Trans>
						Install LibreOffice to preview this file here. Until then, open it
						in Quick Look or its default app.
					</Trans>
				}
			/>
		);
	}
	if (pdf.isPending) {
		return (
			<div className="flex h-full w-full items-center justify-center text-sm text-muted-foreground">
				<Trans>Converting with LibreOffice…</Trans>
			</div>
		);
	}
	if (!bytes) {
		return (
			<DocumentFallback
				filePath={filePath}
				message={<Trans>LibreOffice could not convert this file.</Trans>}
				detail={pdf.error?.message}
				onRetry={() => void pdf.refetch()}
			/>
		);
	}

	return (
		<div className="flex h-full w-full flex-col">
			<div className="min-h-0 flex-1">
				<PdfFrame
					bytes={bytes}
					sourceKey={`${filePath}\0${revision}`}
					title={getBaseName(filePath)}
				/>
			</div>
			<div className="flex justify-end gap-1.5 border-t border-border px-2 py-1">
				<Button
					variant="ghost"
					size="xs"
					onClick={() => openInLibreOffice.mutate({ path: filePath })}
				>
					<LuPencil />
					<Trans>Edit in LibreOffice</Trans>
				</Button>
				<DocumentActions filePath={filePath} compact />
			</div>
		</div>
	);
}
