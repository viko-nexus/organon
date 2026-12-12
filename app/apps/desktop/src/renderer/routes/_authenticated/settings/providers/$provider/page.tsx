import { Trans } from "@lingui/react/macro";
import { createFileRoute, Link } from "@tanstack/react-router";
import { LuChevronRight } from "react-icons/lu";
import {
	getPresetIcon,
	useIsDarkTheme,
} from "renderer/assets/app-icons/preset-icons";
import { GreekIcon } from "renderer/components/icons/GreekIcon";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider/LocalHostServiceProvider";
import { QUOTA_AGENT_LABELS } from "renderer/utils/usage/quotaAgentLabels";
import { z } from "zod";
import { UsageView } from "../../usage/components/UsageView";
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
			<div className="mx-auto w-full max-w-5xl px-6 pt-6">
				<nav className="flex items-center gap-1 text-xs text-muted-foreground">
					<Link to="/settings/providers" className="hover:text-foreground">
						<Trans>Providers</Trans>
					</Link>
					<LuChevronRight className="size-3" />
					<span>{label}</span>
				</nav>
				<div className="mt-3 flex items-center gap-3">
					{icon ? (
						<img src={icon} alt="" className="size-8" />
					) : (
						<GreekIcon name="custom-provider" className="size-8" />
					)}
					<h2 className="text-xl font-semibold">{label}</h2>
				</div>
			</div>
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
