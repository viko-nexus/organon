import { useNavigate } from "@tanstack/react-router";
import { GATED_FEATURES, usePaywall } from "renderer/components/Paywall";
import { useMatchRoute } from "renderer/hooks/useMatchRoute";
import { cloudTrpc } from "renderer/lib/cloud-trpc";
import { useClosePageLayer } from "renderer/routes/_authenticated/_dashboard/components/PageLayerShell";
import {
	pullRequestsSearchFromFilters,
	usePullRequestsFilterStore,
} from "renderer/routes/_authenticated/_dashboard/pull-requests/stores/pullRequestsFilterStore";
import {
	getUsageLastSection,
	usageSectionPath,
} from "renderer/routes/_authenticated/_dashboard/usage/utils/usageLastSection";
import { usePageLayerEnabled } from "renderer/stores/page-layer";

/** The rail's destinations. Each list screen reopens with the filters it last showed. */
export function useDashboardNavigation() {
	const navigate = useNavigate();
	const matchRoute = useMatchRoute();
	const { gateFeature, hasAccess } = usePaywall();
	const cloudUtils = cloudTrpc.useUtils();
	const isPageLayerEnabled = usePageLayerEnabled();
	const closePageLayer = useClosePageLayer();
	// A page open as a layer closes when its sidebar item is clicked again.
	const openOrCloseLayer =
		(isOpen: boolean, open: () => unknown) => (): unknown =>
			isPageLayerEnabled && isOpen ? closePageLayer() : open();

	// Automations are Pro, but an org that already has some (a downgrade) can
	// still reach the list to pause, edit, or delete them; the page gates the
	// actions that need the plan. A Free org with none meets the paywall here.
	// If the list can't be read the answer is unknown, so let the click
	// through: an empty list page gates every action itself, and a wrong
	// paywall on a downgraded org would be the worse mistake.
	const openAutomations = async () => {
		if (hasAccess(GATED_FEATURES.AUTOMATIONS)) {
			navigate({ to: "/automations" });
			return;
		}
		const automations = await cloudUtils.automation.list
			.fetch()
			.catch(() => null);
		if (automations === null || automations.length > 0) {
			navigate({ to: "/automations" });
			return;
		}
		gateFeature(GATED_FEATURES.AUTOMATIONS, () => {
			navigate({ to: "/automations" });
		});
	};

	const isWorkspacesOpen = !!matchRoute({ to: "/v2-workspaces" });
	const isPullRequestsOpen = !!matchRoute({
		to: "/pull-requests",
		fuzzy: true,
	});
	const isMailOpen = !!matchRoute({ to: "/mail", fuzzy: true });
	const isServersOpen = !!matchRoute({ to: "/servers", fuzzy: true });
	const isMessagesOpen = !!matchRoute({ to: "/messages", fuzzy: true });
	const isUsageOpen = !!matchRoute({ to: "/usage", fuzzy: true });

	return {
		isHomeOpen: !!matchRoute({ to: "/new-workspace" }),
		openHome: () => navigate({ to: "/new-workspace" }),

		isWorkspacesOpen,
		openWorkspaces: openOrCloseLayer(isWorkspacesOpen, () =>
			navigate({ to: "/v2-workspaces" }),
		),

		isAutomationsOpen: !!matchRoute({ to: "/automations", fuzzy: true }),
		openAutomations,
		openFailedAutomations: () =>
			navigate({
				to: "/automations/runs",
				search: { status: "failed", scope: "mine" },
			}),

		isPullRequestsOpen,
		openPullRequests: openOrCloseLayer(isPullRequestsOpen, () => {
			const pullRequestsFilters = usePullRequestsFilterStore.getState();
			return navigate({
				to: "/pull-requests",
				search: pullRequestsSearchFromFilters({
					search: pullRequestsFilters.search,
					projectFilters: pullRequestsFilters.projectFilters,
					authorFilter: pullRequestsFilters.authorFilter,
					reviewerFilter: pullRequestsFilters.reviewerFilter,
					reviewFilter: pullRequestsFilters.reviewFilter,
					includeClosed: pullRequestsFilters.includeClosed,
					mergedOnly: pullRequestsFilters.mergedOnly,
				}),
			});
		}),

		isMailOpen,
		openMail: openOrCloseLayer(isMailOpen, () => navigate({ to: "/mail" })),
		isServersOpen,
		openServers: openOrCloseLayer(isServersOpen, () =>
			navigate({ to: "/servers" }),
		),

		isMessagesOpen,
		openMessages: openOrCloseLayer(isMessagesOpen, () =>
			navigate({ to: "/messages" }),
		),

		isPluginsOpen: !!matchRoute({ to: "/plugins", fuzzy: true }),
		openPlugins: () => navigate({ to: "/plugins" }),

		// Reopens whichever Usage section (token / machine resources) was
		// visited last.
		isUsageOpen,
		openUsage: openOrCloseLayer(isUsageOpen, () =>
			navigate({ to: usageSectionPath(getUsageLastSection()) }),
		),
	};
}
