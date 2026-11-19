import { getBaseName } from "renderer/lib/pathBasename";
import { PdfFrame } from "../../../components/PdfFrame";
import type { ViewProps } from "../../types";

export function PdfView({ document, filePath }: ViewProps) {
	if (document.content.kind !== "bytes") {
		return null;
	}

	return (
		<PdfFrame
			bytes={document.content.value}
			sourceKey={`${filePath}\0${document.content.revision}`}
			title={getBaseName(filePath)}
		/>
	);
}
