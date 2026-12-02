import { Trans, useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { cn } from "@organon/ui/utils";
import { useState } from "react";
import { LuPlus, LuRefreshCw, LuSettings2 } from "react-icons/lu";
import { useV2AgentConfigs } from "renderer/hooks/useV2AgentConfigs";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import {
	type NineRouterUsageResult,
	nineRouterAgentServerUrl,
	nineRouterDashboardUrl,
} from "shared/nine-router";
import { ManageInProviders } from "../ManageInProviders";
import { NineRouterAccountCard } from "./components/NineRouterAccountCard";
import { NineRouterLoginCard } from "./components/NineRouterLoginCard";
import { NineRouterServerDialog } from "./components/NineRouterServerDialog";
import { showNineRouterUsage } from "./utils/showNineRouterUsage";

const USAGE_REFETCH_INTERVAL_MS = 5 * 60_000;

/** 9Router: a link to its dashboard and the quota of each account in it; with
 * `manage` (the Providers page), also its sign-in and server. */
export function NineRouterUsageSection({
	hideEmails,
	manage,
}: {
	hideEmails: boolean;
	manage: boolean;
}) {
	const { t } = useLingui();
	const [isDialogOpen, setIsDialogOpen] = useState(false);
	const [isRefreshing, setIsRefreshing] = useState(false);
	const utils = electronTrpc.useUtils();
	const { activeHostUrl } = useLocalHostService();
	const { data: agentConfigs } = useV2AgentConfigs(activeHostUrl);
	// Usage follows the 9Router agent's address until another is chosen.
	const agentUrl = nineRouterAgentServerUrl(agentConfigs ?? []);
	const { data: status } = electronTrpc.nineRouter.status.useQuery();
	const { data: server } = electronTrpc.nineRouter.server.useQuery({
		agentUrl,
	});
	const visible = showNineRouterUsage(
		status && {
			installed: status.installed,
			providerAdded: status.settings.providerAdded,
		},
		server,
	);
	const usage = electronTrpc.nineRouter.usage.useQuery(
		{ agentUrl },
		{
			enabled: visible,
			refetchInterval: USAGE_REFETCH_INTERVAL_MS,
		},
	);
	const openUrl = electronTrpc.external.openUrl.useMutation();
	const signIn = electronTrpc.nineRouter.signIn.useMutation({
		onSuccess: ({ signedIn }) => {
			if (!signedIn) return;
			void utils.nineRouter.server.invalidate();
			void utils.nineRouter.usage.invalidate();
		},
	});
	const signOut = electronTrpc.nineRouter.signOut.useMutation({
		onSuccess: () => {
			void utils.nineRouter.server.invalidate();
			void utils.nineRouter.usage.invalidate();
		},
	});
	if (!visible || !server) return null;

	// Adding or switching the sign-in uses the server's SSO when it has one,
	// else its dashboard password.
	const startSignIn = () => {
		if (server.sso) signIn.mutate({ agentUrl });
		else setIsDialogOpen(true);
	};
	const loginMethod = server.ssoSignedIn
		? "sso"
		: server.hasPassword
			? "password"
			: null;

	const refresh = () => {
		setIsRefreshing(true);
		void utils.nineRouter.usage
			.fetch({ agentUrl, force: true })
			.then((result) => utils.nineRouter.usage.setData({ agentUrl }, result))
			.catch(() => {})
			.finally(() => setIsRefreshing(false));
	};

	return (
		<section className="flex flex-col gap-1.5">
			<div className="flex items-center gap-1.5">
				<span className="text-xs font-medium">9Router</span>
				<span className="truncate text-[10px] text-muted-foreground">
					{server.url}
					{server.source === "agent" && (
						<>
							{" · "}
							<Trans>from the 9Router agent</Trans>
						</>
					)}
				</span>
				<div className="ml-auto flex items-center gap-0.5">
					{manage ? (
						<Button
							variant="ghost"
							size="sm"
							className="h-5 gap-1 px-1.5 text-[10px] text-muted-foreground"
							disabled={signIn.isPending}
							onClick={startSignIn}
						>
							<LuPlus className="size-3" />
							<Trans>Add account</Trans>
						</Button>
					) : (
						<ManageInProviders provider="9Router" />
					)}
					<Button
						variant="ghost"
						size="sm"
						className="h-5 px-1.5 text-[10px] text-muted-foreground"
						onClick={() => openUrl.mutate(nineRouterDashboardUrl(server.url))}
					>
						<Trans>Open dashboard</Trans>
					</Button>
					{manage && (
						<Button
							variant="ghost"
							size="icon"
							className="size-5"
							aria-label={t({ message: "9Router server" })}
							onClick={() => setIsDialogOpen(true)}
						>
							<LuSettings2 className="size-3" />
						</Button>
					)}
					<Button
						variant="ghost"
						size="icon"
						className="size-5"
						aria-label={t({ message: "Refresh 9Router usage" })}
						disabled={isRefreshing || usage.isFetching}
						onClick={refresh}
					>
						<LuRefreshCw
							className={cn(
								"size-3",
								(isRefreshing || usage.isFetching) && "animate-spin",
							)}
						/>
					</Button>
				</div>
			</div>
			{manage && loginMethod && (
				<NineRouterLoginCard
					serverUrl={server.url}
					method={loginMethod}
					onSwitchSignIn={startSignIn}
					onRemove={() => signOut.mutate({ agentUrl })}
					removing={signOut.isPending}
				/>
			)}
			<NineRouterUsageBody
				result={usage.data}
				serverUrl={server.url}
				hideEmails={hideEmails}
				manage={manage}
				onOpenServer={() => setIsDialogOpen(true)}
				sso={
					server.sso
						? {
								label: server.ssoLabel ?? t({ message: "Sign in with SSO" }),
								pending: signIn.isPending,
								start: () => signIn.mutate({ agentUrl }),
							}
						: null
				}
			/>
			<NineRouterServerDialog
				open={isDialogOpen}
				onOpenChange={setIsDialogOpen}
				server={server}
				agentUrl={agentUrl}
			/>
		</section>
	);
}

function Notice({
	children,
	action,
}: {
	children: React.ReactNode;
	action?: React.ReactNode;
}) {
	return (
		<div className="flex items-center gap-2 rounded-lg border border-dashed px-3 py-2 text-[11px] text-muted-foreground">
			<span className="min-w-0 flex-1">{children}</span>
			{action}
		</div>
	);
}

function NineRouterUsageBody({
	result,
	serverUrl,
	hideEmails,
	manage,
	onOpenServer,
	sso,
}: {
	result: NineRouterUsageResult | undefined;
	serverUrl: string;
	hideEmails: boolean;
	/** Without it, a sign-in the quota needs points to the Providers page. */
	manage: boolean;
	onOpenServer: () => void;
	/** The server's SSO (for example Google), when it has one. */
	sso: { label: string; pending: boolean; start: () => void } | null;
}) {
	const ssoButton = manage && sso && (
		<Button
			size="sm"
			className="h-6 text-[11px]"
			disabled={sso.pending}
			onClick={sso.start}
		>
			{sso.pending ? <Trans>Signing in…</Trans> : sso.label}
		</Button>
	);
	const passwordButton = !manage ? (
		<ManageInProviders provider="9Router" />
	) : (
		<Button
			size="sm"
			variant="outline"
			className="h-6 text-[11px]"
			onClick={onOpenServer}
		>
			<Trans>Enter password</Trans>
		</Button>
	);
	if (!result) {
		return (
			<Notice>
				<Trans>Reading usage…</Trans>
			</Notice>
		);
	}
	switch (result.state) {
		case "no_password":
			return sso ? (
				<Notice
					action={
						<div className="flex shrink-0 items-center gap-1.5">
							{ssoButton}
							{passwordButton}
						</div>
					}
				>
					<Trans>Sign in to {serverUrl} to see its accounts' quota.</Trans>
				</Notice>
			) : (
				<Notice action={passwordButton}>
					<Trans>
						Enter the dashboard password of {serverUrl} to see its accounts'
						quota.
					</Trans>
				</Notice>
			);
		case "signed_out":
			return (
				<Notice action={ssoButton || passwordButton}>
					<Trans>
						The sign-in to {serverUrl} has ended. Sign in again to see its
						accounts' quota.
					</Trans>
				</Notice>
			);
		case "wrong_password":
			return (
				<Notice action={passwordButton}>
					<Trans>9Router did not accept the saved password.</Trans>
				</Notice>
			);
		case "locked": {
			const seconds = result.retryAfterSeconds;
			return (
				<Notice>
					<Trans>
						9Router paused logins after failed attempts. Try again in {seconds}{" "}
						s.
					</Trans>
				</Notice>
			);
		}
		case "login_refused":
		case "unreachable": {
			const reason = result.message;
			return (
				<Notice>
					<Trans>
						Could not read {serverUrl}: {reason}
					</Trans>
				</Notice>
			);
		}
		case "ok":
			return result.accounts.length === 0 ? (
				<Notice>
					<Trans>No accounts are logged in to this 9Router.</Trans>
				</Notice>
			) : (
				<div className="grid gap-2 md:grid-cols-2">
					{result.accounts.map((account) => (
						<NineRouterAccountCard
							key={account.id}
							account={account}
							hideEmails={hideEmails}
						/>
					))}
				</div>
			);
	}
}
