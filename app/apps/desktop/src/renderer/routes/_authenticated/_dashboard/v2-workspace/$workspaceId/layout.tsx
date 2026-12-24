import { createFileRoute, Outlet } from "@tanstack/react-router";
import { V2WorkspaceScope } from "../components/V2WorkspaceScope";

export const Route = createFileRoute(
	"/_authenticated/_dashboard/v2-workspace/$workspaceId",
)({
	remountDeps: ({ params }) => ({ workspaceId: params.workspaceId }),
	component: V2WorkspaceLayout,
});

function V2WorkspaceLayout() {
	// Owned by this segment, so the param is available by definition.
	const { workspaceId } = Route.useParams();
	return (
		<V2WorkspaceScope workspaceId={workspaceId}>
			<Outlet />
		</V2WorkspaceScope>
	);
}
