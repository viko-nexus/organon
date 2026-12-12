import { createFileRoute } from "@tanstack/react-router";
import { AgentProfilesSettings } from "./components/AgentProfilesSettings";

export const Route = createFileRoute(
	"/_authenticated/settings/agent-profiles/",
)({
	component: AgentProfilesSettings,
});
