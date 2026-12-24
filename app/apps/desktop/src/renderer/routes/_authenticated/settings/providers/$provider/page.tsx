import { Trans } from "@lingui/react/macro";
import { createFileRoute, Link } from "@tanstack/react-router";
import {
	getPresetIcon,
	useIsDarkTheme,
} from "renderer/assets/app-icons/preset-icons";
import { GreekIcon } from "renderer/components/icons/GreekIcon";
import { UsageView } from "renderer/routes/_authenticated/_dashboard/usage/components/UsageView";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider/LocalHostServiceProvider";
import { QUOTA_AGENT_LABELS } from "renderer/utils/usage/quotaAgentLabels";
import { z } from "zod";
import { SettingsDetailHeader } from "../../components/SettingsDetailHeader";
import { PROVIDER_IDS } from "../components/ProviderList";
import { ProviderRuntime } from "./components/ProviderRuntime";

export const Route = createFileRoute(
	"/_authenticated/settings/providers/$provider/",
)({
	params: {
		parse: ({ provider }) => ({
			provider: z.enum(PROVIDER_IDS).parse(provider),
		}),
	},
	validateSearch: z.object({ accountKey: z.string().optional() }),
	component: ProviderPage,
});

/** One provider's page, after OpenBot's: its header, then its accounts. */
function ProviderPage() {
	const { activeHostUrl } = useLocalHostService();
	const { provider } = Route.useParams();
	const { accountKey } = Route.useSearch();
	const isDark = useIsDarkTheme();
	const label =
		provider === "9router" ? "9Router" : QUOTA_AGENT_LABELS[provider];
	const icon = provider === "9router" ? null : getPresetIcon(provider, isDark);

	return (
		<div className="flex flex-col">
			<SettingsDetailHeader
				title={label}
				parentLink={
					<Link to="/settings/providers">
						<Trans>Providers</Trans>
					</Link>
				}
				icon={
					icon ? (
						<img src={icon} alt="" className="size-8" />
					) : (
						<GreekIcon name="custom-provider" className="size-8" />
					)
				}
			/>
			{provider !== "9router" && (
				<ProviderRuntime hostUrl={activeHostUrl} provider={provider} />
			)}
			<UsageView
				hostUrl={activeHostUrl}
				only={provider}
				focusedAccountKey={accountKey}
				focusedAgent={provider}
			/>
		</div>
	);
}
