import { createFileRoute } from "@tanstack/react-router";
import { redirectToDashboardUsage } from "../../utils/dashboardUsageHref";

// Usage moved under the dashboard (phase 22); old links keep working.
export const Route = createFileRoute(
	"/_authenticated/settings/usage/workspace/$workspaceName/",
)({
	beforeLoad: redirectToDashboardUsage,
});
