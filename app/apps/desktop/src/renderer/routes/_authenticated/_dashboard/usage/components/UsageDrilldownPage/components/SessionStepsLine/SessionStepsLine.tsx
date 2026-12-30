import { Plural } from "@lingui/react/macro";
import { formatTokens } from "@organon/shared/format-tokens";

export function SessionStepsLine({
	contextTokens,
	steps,
}: {
	contextTokens: number;
	steps: number;
}) {
	const perStep = formatTokens(Math.round(contextTokens / steps));
	return (
		<span className="text-muted-foreground">
			<Plural
				value={steps}
				one={`${perStep}/step · # step`}
				other={`${perStep}/step · # steps`}
			/>
		</span>
	);
}
