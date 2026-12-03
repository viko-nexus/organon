import { useNavigate } from "@tanstack/react-router";
import { useHostUsageQuota } from "renderer/hooks/host-service/useHostUsageQuota";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider/LocalHostServiceProvider";
import { useSettings } from "renderer/stores/settings";
import { QuotaRing } from "./components/QuotaRing";
import { selectQuotaRings } from "./utils/selectQuotaRings";

export function QuotaRings({
	hoverCardSide,
}: {
	hoverCardSide: "right" | "top";
}) {
	const navigate = useNavigate();
	const { activeHostUrl } = useLocalHostService();
	const isShown = useSettings((s) => s.showQuotaRings);
	const quota = useHostUsageQuota(isShown ? activeHostUrl : null);
	if (!isShown) return null;
	const entries = selectQuotaRings(quota.data ?? []);

	return entries.map((entry) => (
		<QuotaRing
			key={entry.account.accountKey}
			entry={entry}
			hoverCardSide={hoverCardSide}
			onOpen={() =>
				navigate({
					to: "/settings/providers",
					search: {
						agent: entry.account.agent,
						accountKey: entry.account.accountKey,
					},
				})
			}
		/>
	));
}
