import { createFileRoute } from "@tanstack/react-router";
import { useWorkspaceHostUrl } from "renderer/hooks/host-service/useWorkspaceHostUrl";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider/LocalHostServiceProvider";
import { z } from "zod";
import { UsageHistorySection } from "./components/UsageHistorySection";
import { useRecordUsageSection } from "./hooks/useRecordUsageSection";

export const Route = createFileRoute("/_authenticated/_dashboard/usage/")({
	validateSearch: z.object({
		workspaceId: z.string().optional(),
	}),
	component: UsagePage,
});

function UsagePage() {
	const { activeHostUrl } = useLocalHostService();
	const { workspaceId } = Route.useSearch();
	const workspaceHostUrl = useWorkspaceHostUrl(workspaceId ?? null);
	useRecordUsageSection("token");

	return (
		<div className="mx-auto flex min-h-full w-full max-w-5xl flex-col gap-3 px-6 py-4">
			<UsageHistorySection
				hostUrl={workspaceId ? workspaceHostUrl : activeHostUrl}
			/>
		</div>
	);
}
