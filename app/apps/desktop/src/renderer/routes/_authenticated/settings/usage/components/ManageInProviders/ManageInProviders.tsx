import { Trans, useLingui } from "@lingui/react/macro";
import { Link } from "@tanstack/react-router";

/** On the Usage page, where a provider's accounts are managed. */
export function ManageInProviders({ provider }: { provider: string }) {
	const { t } = useLingui();
	return (
		<Link
			to="/settings/providers"
			aria-label={t({ message: `Manage ${provider} accounts in Providers` })}
			className="ml-auto text-[10px] text-muted-foreground hover:text-foreground hover:underline"
		>
			<Trans>Manage in Providers</Trans>
		</Link>
	);
}
