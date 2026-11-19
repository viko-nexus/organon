import { Trans } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import type { ReactNode } from "react";
import { DocumentActions } from "../DocumentActions";

interface DocumentFallbackProps {
	filePath: string;
	message: ReactNode;
	detail?: string;
	onRetry?: () => void;
}

export function DocumentFallback({
	filePath,
	message,
	detail,
	onRetry,
}: DocumentFallbackProps) {
	const name = filePath.split(/[/\\]/).pop() ?? filePath;
	return (
		<div className="flex h-full w-full flex-col items-center justify-center gap-3 p-6 text-center">
			<div className="text-sm font-medium">{name}</div>
			<div className="max-w-md text-xs text-muted-foreground">{message}</div>
			{detail && (
				<div className="max-w-md break-words text-xs text-muted-foreground/70">
					{detail}
				</div>
			)}
			<div className="flex flex-wrap items-center justify-center gap-1.5">
				{onRetry && (
					<Button variant="outline" size="sm" onClick={onRetry}>
						<Trans>Retry</Trans>
					</Button>
				)}
				<DocumentActions filePath={filePath} />
			</div>
		</div>
	);
}
