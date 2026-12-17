import { useLingui } from "@lingui/react/macro";
import { errorMessage } from "@organon/i18n/errors";
import type { AgentSkill } from "../../../../hooks/useAgentSkills";
import { useSkillLibrary } from "../../../../hooks/useSkillLibrary";
import { GiveButton } from "../GiveButton";

/** OpenBot's Local tab: the skills kept on this Mac, for any agent to get. */
export function SkillLibrary({
	hostUrl,
	agentSkills,
	disabled,
	onOpen,
	onGive,
}: {
	hostUrl: string | null;
	agentSkills: AgentSkill[];
	disabled: boolean;
	onOpen: (slug: string) => void;
	onGive: (skill: { slug: string; path: string }) => void;
}) {
	const { t } = useLingui();
	const { list } = useSkillLibrary(hostUrl);
	if (list.isError) {
		return (
			<p role="alert" className="text-sm text-destructive">
				{errorMessage(
					list.error,
					t({ message: "The skill library could not be loaded." }),
				)}
			</p>
		);
	}
	if (!list.data?.skills.length) {
		return (
			<p className="py-6 text-center text-sm text-muted-foreground">
				{list.isPending
					? t({ message: "Loading…" })
					: t({
							message:
								"No skills here yet. Create one, or ask an agent in a chat to make a skill out of what it just did.",
						})}
			</p>
		);
	}
	return (
		<ul className="flex max-h-[50vh] flex-col divide-y divide-border overflow-y-auto rounded-lg border border-border">
			{list.data.skills.map((skill) => (
				<li key={skill.slug} className="flex items-center gap-3 px-3 py-2">
					<button
						type="button"
						className="min-w-0 flex-1 text-left"
						onClick={() => onOpen(skill.slug)}
					>
						<span className="flex items-center gap-2">
							<span className="truncate text-sm font-medium hover:underline">
								{skill.slug}
							</span>
							<span className="text-xs tabular-nums text-muted-foreground">
								{t({ message: `v${skill.revision}` })}
							</span>
						</span>
						<span
							className={
								skill.problem
									? "block text-xs text-destructive"
									: "line-clamp-2 text-xs text-muted-foreground"
							}
						>
							{skill.problem ?? skill.description}
						</span>
					</button>
					<GiveButton
						slug={skill.slug}
						revision={skill.revision}
						has={agentSkills.find((entry) => entry.slug === skill.slug)}
						disabled={disabled}
						onGive={() => onGive(skill)}
					/>
				</li>
			))}
		</ul>
	);
}
