import { useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import type { AgentSkill } from "../../../../hooks/useAgentSkills";

/** Gives the agent a revision of a library skill; it says what that does to the one it has. */
export function GiveButton({
	slug,
	revision,
	has,
	disabled,
	onGive,
}: {
	slug: string;
	revision: number;
	/** The skill of that name the agent has now. */
	has: AgentSkill | undefined;
	disabled: boolean;
	onGive: () => void;
}) {
	const { t } = useLingui();
	const same = has?.revision === revision;
	const label = () => {
		if (!has) return t({ message: "Add to agent" });
		if (same) return t({ message: "Added" });
		if (has.revision === null) return t({ message: "Replace" });
		return has.revision < revision
			? t({ message: "Update" })
			: t({ message: "Use this version" });
	};
	return (
		<Button
			size="sm"
			variant="outline"
			aria-label={`${label()}: ${slug}`}
			disabled={disabled || same}
			onClick={onGive}
		>
			{label()}
		</Button>
	);
}
