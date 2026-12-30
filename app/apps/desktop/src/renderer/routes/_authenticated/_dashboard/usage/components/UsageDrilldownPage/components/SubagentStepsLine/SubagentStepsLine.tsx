import { Plural } from "@lingui/react/macro";

export function SubagentStepsLine({
	steps,
	percent,
}: {
	steps: number;
	percent: number;
}) {
	return (
		<div className="text-[10px] text-muted-foreground tabular-nums">
			<Plural
				value={steps}
				one={`Sub-agents: # step (${percent}%)`}
				other={`Sub-agents: # steps (${percent}%)`}
			/>
		</div>
	);
}
