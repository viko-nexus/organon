import { FEATURE_FLAGS } from "@organon/shared/constants";
import { createFileRoute } from "@tanstack/react-router";
import { Redirect } from "renderer/components/Redirect";
import { useFeatureFlagEnabled } from "renderer/lib/feature-flags";
import { CloudWorkspaceRecordScreen } from "./components/CloudWorkspaceRecordScreen";

export const Route = createFileRoute(
	"/_authenticated/_dashboard/cloud-workspaces/$workspaceId/",
)({
	component: CloudWorkspaceRecordPage,
});

function CloudWorkspaceRecordPage() {
	const { workspaceId } = Route.useParams();
	const isEnabled = useFeatureFlagEnabled(FEATURE_FLAGS.CLOUD_WORKSPACES);
	if (isEnabled === undefined) return null;
	if (!isEnabled) return <Redirect to="/v2-workspaces" />;
	return <CloudWorkspaceRecordScreen workspaceId={workspaceId} />;
}
