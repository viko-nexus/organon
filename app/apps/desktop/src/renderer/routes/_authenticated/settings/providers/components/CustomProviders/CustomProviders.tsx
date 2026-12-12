import { Trans, useLingui } from "@lingui/react/macro";
import type { HostAgentConfig } from "@organon/host-service/settings";
import { errorMessage } from "@organon/i18n/errors";
import { Button } from "@organon/ui/button";
import { toast } from "@organon/ui/sonner";
import { useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { LuChevronRight, LuPlus, LuTrash2 } from "react-icons/lu";
import { GreekIcon } from "renderer/components/icons/GreekIcon";
import {
	useV2AgentConfigs,
	V2_AGENT_CONFIGS_QUERY_KEY,
} from "renderer/hooks/useV2AgentConfigs";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { isNineRouterConfig } from "renderer/routes/_authenticated/utils/providerEntries";
import { AddCustomProviderDialog } from "./components/AddCustomProviderDialog";
import { RemoveCustomProviderDialog } from "./components/RemoveCustomProviderDialog";
import { isCustomProvider, providerAccount } from "./utils/customProviders";

/** OpenBot's custom providers: 9Router, then the endpoints added here, with Add and Remove. */
export function CustomProviders({
	hostUrl,
	query,
}: {
	hostUrl: string | null;
	query: string;
}) {
	const { t } = useLingui();
	const queryClient = useQueryClient();
	const { data: configs } = useV2AgentConfigs(hostUrl);
	const [adding, setAdding] = useState(false);
	const [removing, setRemoving] = useState<HostAgentConfig | null>(null);
	const [isRemoving, setIsRemoving] = useState(false);

	const needle = query.trim().toLowerCase();
	const matches = (label: string) => label.toLowerCase().includes(needle);
	const custom = (configs ?? []).filter(
		(config) => isCustomProvider(config) && matches(config.label),
	);
	const hasNineRouter = (configs ?? []).some(isNineRouterConfig);
	const showNineRouter = matches("9Router");

	const remove = async () => {
		if (!removing || !hostUrl) return;
		setIsRemoving(true);
		const client = getHostServiceClientByUrl(hostUrl);
		try {
			// Key first: a provider left without one refuses to launch.
			await client.providers.deleteKey.mutate({
				configId: providerAccount(removing),
			});
			await client.settings.agentConfigs.remove.mutate({ id: removing.id });
			await queryClient.invalidateQueries({
				queryKey: V2_AGENT_CONFIGS_QUERY_KEY,
			});
			setRemoving(null);
		} catch (error) {
			toast.error(errorMessage(error));
		} finally {
			setIsRemoving(false);
		}
	};

	return (
		<section className="space-y-1.5">
			<div className="flex items-center">
				<h3 className="text-xs font-medium text-muted-foreground">
					<Trans>Custom providers</Trans>
				</h3>
				<Button
					variant="ghost"
					size="sm"
					className="ml-auto h-6 gap-1 px-1.5 text-xs"
					disabled={!hostUrl}
					onClick={() => setAdding(true)}
				>
					<LuPlus className="size-3" />
					<Trans>Add custom provider</Trans>
				</Button>
			</div>
			{(showNineRouter || custom.length > 0) && (
				<ul className="divide-y divide-border overflow-hidden rounded-lg border border-border">
					{showNineRouter && (
						<li>
							<Link
								to="/settings/providers/$provider"
								params={{ provider: "9router" }}
								className="flex items-center gap-3 px-3 py-2.5 text-sm hover:bg-fill-hover"
							>
								<GreekIcon
									name="custom-provider"
									className="size-5 text-muted-foreground"
								/>
								<span className="min-w-0 flex-1">
									<span className="block font-medium">9Router</span>
									<span className="block text-xs text-muted-foreground">
										{hasNineRouter ? (
											<Trans>Set up as an agent</Trans>
										) : (
											<Trans>Not set up</Trans>
										)}
									</span>
								</span>
								<LuChevronRight className="size-4 text-muted-foreground" />
							</Link>
						</li>
					)}
					{custom.map((config) => (
						<li
							key={config.id}
							className="flex items-center gap-3 px-3 py-2.5 text-sm"
						>
							<GreekIcon
								name="custom-provider"
								className="size-5 text-muted-foreground"
							/>
							<span className="min-w-0 flex-1">
								<span className="block font-medium">{config.label}</span>
								<span className="block truncate text-xs text-muted-foreground">
									{config.env.ANTHROPIC_BASE_URL}
									{config.env.ANTHROPIC_MODEL
										? ` · ${config.env.ANTHROPIC_MODEL}`
										: ""}
								</span>
							</span>
							<Button
								variant="ghost"
								size="icon"
								className="size-7"
								aria-label={t({ message: `Remove ${config.label}` })}
								onClick={() => setRemoving(config)}
							>
								<LuTrash2 className="size-3.5" />
							</Button>
						</li>
					))}
				</ul>
			)}
			{hostUrl && (
				<AddCustomProviderDialog
					hostUrl={hostUrl}
					open={adding}
					onOpenChange={setAdding}
				/>
			)}
			<RemoveCustomProviderDialog
				label={removing?.label ?? null}
				onOpenChange={(open) => {
					if (!open && !isRemoving) setRemoving(null);
				}}
				onConfirm={() => void remove()}
				isRemoving={isRemoving}
			/>
		</section>
	);
}
