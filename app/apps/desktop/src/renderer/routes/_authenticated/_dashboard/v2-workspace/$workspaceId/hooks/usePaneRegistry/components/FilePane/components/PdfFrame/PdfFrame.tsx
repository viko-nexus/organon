import { useEffect, useState } from "react";

interface PdfFrameProps {
	bytes: Uint8Array;
	/** Changes when the PDF changes, so a stale URL is never shown. */
	sourceKey: string;
	title: string;
}

/** Shows PDF bytes in Chromium's built-in PDF viewer. */
export function PdfFrame({ bytes, sourceKey, title }: PdfFrameProps) {
	const [source, setSource] = useState<{
		key: string;
		url: string;
	} | null>(null);

	useEffect(() => {
		const url = URL.createObjectURL(
			new Blob([bytes as BlobPart], { type: "application/pdf" }),
		);
		setSource({ key: sourceKey, url });
		return () => URL.revokeObjectURL(url);
	}, [bytes, sourceKey]);

	if (!source || source.key !== sourceKey) {
		return null;
	}

	return (
		<iframe
			src={source.url}
			title={title}
			className="h-full w-full border-0 bg-background"
		/>
	);
}
