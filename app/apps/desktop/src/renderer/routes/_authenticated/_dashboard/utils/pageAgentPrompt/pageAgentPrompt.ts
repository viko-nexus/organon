// Agent instructions, not interface copy. Claude plugins use organon:page;
// managed skill directories expose the same skill as organon-page.
const INTRO =
	"Help me create and publish a Organon Page using the Organon Pages skill.";

const LOAD_SKILL =
	"First load and follow the Pages skill: organon:page in the Organon plugin, or organon-page in your available skills. Read its SKILL.md before creating content. If neither name is available, look for the installed Organon Pages skill; if it is missing, explain that setup is needed instead of substituting a generic HTML workflow or a Claude artifact.";

const ASK_WHAT_TO_CREATE =
	"Explain briefly that you will publish a page my teammates can open and comment on, then ask what I want to create and who it is for. Examples include a design doc, report, or proposal. Gather any source material needed.";

const BUILD_AND_PUBLISH = `Before building, run organon pages --help and organon auth whoami to check that the CLI supports Pages and is authenticated. Follow the skill's content policy and design guidance. Keep the source inside this workspace and verify it renders correctly.

Publish with organon pages publish, following the skill's instructions. Creating an HTML file or opening a local preview does not complete this task. Only report it as published after the command succeeds and returns a page URL.

Return the published link and explain how teammates can pin comments to the page. If authentication or upload fails, report the failing command and actual error clearly; do not claim the page is ready.`;

export function buildPageAgentPrompt(request?: string): string {
	const trimmed = request?.trim();
	const brief = trimmed
		? `This is what the page should cover:\n\n${trimmed}\n\nUse this workspace as the source material. Ask me only if something essential is missing.`
		: ASK_WHAT_TO_CREATE;
	return [INTRO, LOAD_SKILL, brief, BUILD_AND_PUBLISH].join("\n\n");
}
