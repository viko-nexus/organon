import { msg } from "@lingui/core/macro";
import { Trans, useLingui } from "@lingui/react/macro";
import { i18n } from "@organon/i18n";
import { errorMessage } from "@organon/i18n/errors";
import { Button } from "@organon/ui/button";
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuItem,
	DropdownMenuTrigger,
} from "@organon/ui/dropdown-menu";
import { toast } from "@organon/ui/sonner";
import { Tooltip, TooltipContent, TooltipTrigger } from "@organon/ui/tooltip";
import { cn } from "@organon/ui/utils";
import { useEffect, useRef, useState } from "react";
import {
	LuCheck,
	LuCircle,
	LuCircleCheck,
	LuCopy,
	LuEllipsis,
	LuExternalLink,
	LuEye,
	LuEyeOff,
	LuPlus,
	LuRefreshCw,
} from "react-icons/lu";
import {
	getPresetIcon,
	useIsDarkTheme,
} from "renderer/assets/app-icons/preset-icons";
import { QuotaWindowRow } from "renderer/components/QuotaWindowRow";
import type { UsageAccount } from "renderer/hooks/host-service/useHostUsageQuota";
import { useHostUsageQuota } from "renderer/hooks/host-service/useHostUsageQuota";
import { useCopyToClipboard } from "renderer/hooks/useCopyToClipboard";
import { QUOTA_AGENT_LABELS } from "renderer/utils/usage/quotaAgentLabels";
import { type AccountPool, useAccountPool } from "../../hooks/useAccountPool";
import { useRemoveUsageAccount } from "../../hooks/useRemoveUsageAccount";
import { useRestartAgentSessions } from "../../hooks/useRestartAgentSessions";
import { useSetDefaultUsageAccount } from "../../hooks/useSetDefaultUsageAccount";
import { NineRouterUsageSection } from "../NineRouterUsageSection";
import { AccountPoolSetting } from "./components/AccountPoolSetting";
import type { SwitchSignInTarget } from "./components/AddAccountDialog";
import { AddAccountDialog } from "./components/AddAccountDialog";
import { RemoveAccountDialog } from "./components/RemoveAccountDialog";
import type { RestartSessionsPrompt } from "./components/RestartSessionsDialog";
import { RestartSessionsDialog } from "./components/RestartSessionsDialog";
import {
	type AccountAction,
	accountActions,
	addAccountAction,
	addsOwnLogin,
} from "./utils/accountActions";
import { API_BILLING_LINKS } from "./utils/apiBilling";
import { dedupeUsageAccounts } from "./utils/dedupeUsageAccounts";
import { switchSignInCommand } from "./utils/switchSignInCommand";
import type { ManagedAgent, QuotaAgent } from "./utils/visibleQuotaAgents";
import { isManagedAgent, visibleQuotaAgents } from "./utils/visibleQuotaAgents";

/** Re-auth command for agents whose logins Organon only reads. */
const READ_ONLY_LOGIN_COMMANDS: Record<
	Exclude<QuotaAgent, ManagedAgent>,
	string
> = {
	grok: "grok login",
	agy: "agy",
	opencode: "opencode auth login",
};

function creditsLine(account: UsageAccount): string | null {
	if (account.creditsBalance !== null) {
		const balance = account.creditsBalance.toFixed(2);
		return i18n._(
			msg({
				message: `$${balance} credits`,
			}),
		);
	}
	if (account.extraUsage) {
		const used = (account.extraUsage.usedCents / 100).toFixed(2);
		const limit = (account.extraUsage.limitCents / 100).toFixed(2);
		return i18n._(
			msg({
				message: `extra $${used} of $${limit}`,
			}),
		);
	}
	return null;
}

const DEFAULT_TITLE = msg({
	message:
		"New agent launches use this account. Relaunch a running agent to switch it.",
});

/** Why an account action cannot run from Organon, for its provider. */
function useActionReason() {
	const { t } = useLingui();
	return (action: AccountAction, agent: QuotaAgent): string | null => {
		if (action.enabled) return null;
		const label = QUOTA_AGENT_LABELS[agent];
		return action.reason === "agent_own_login"
			? t({
					message: `This is ${label}'s own sign-in, which it also uses outside Organon. Sign out in ${label} itself.`,
				})
			: t({
					message: `${label} signs in from its own app or CLI, not from Organon.`,
				});
	};
}

function AccountMenuItem({
	action,
	agent,
	onSelect,
	destructive = false,
	children,
}: {
	action: AccountAction;
	agent: QuotaAgent;
	onSelect: () => void;
	destructive?: boolean;
	children: React.ReactNode;
}) {
	const reasonFor = useActionReason();
	const reason = reasonFor(action, agent);
	return (
		<DropdownMenuItem
			variant={destructive ? "destructive" : "default"}
			disabled={!action.enabled}
			onClick={action.enabled ? onSelect : undefined}
			className="flex-col items-start gap-0.5"
		>
			<span>{children}</span>
			{reason && (
				<span className="text-[10px] leading-snug text-muted-foreground">
					{reason}
				</span>
			)}
		</DropdownMenuItem>
	);
}

/** "Add account" sits on every provider; one that cannot add here says why. */
function AddAccountButton({
	agent,
	disabled,
	onAdd,
}: {
	agent: QuotaAgent;
	disabled: boolean;
	onAdd: () => void;
}) {
	const reasonFor = useActionReason();
	const action = addAccountAction(agent);
	const reason = reasonFor(action, agent);
	const button = (
		<Button
			variant="ghost"
			size="sm"
			className="h-5 gap-1 px-1.5 text-[10px] text-muted-foreground"
			disabled={disabled || !action.enabled}
			onClick={onAdd}
		>
			<LuPlus className="size-3" />
			<Trans>Add account</Trans>
		</Button>
	);
	if (!reason) return <div className="ml-auto">{button}</div>;
	return (
		<Tooltip>
			<TooltipTrigger asChild>
				{/* A disabled button gets no pointer events; the span shows the tip. */}
				<span className="ml-auto">{button}</span>
			</TooltipTrigger>
			<TooltipContent className="max-w-64">{reason}</TooltipContent>
		</Tooltip>
	);
}

function AccountCard({
	account,
	onMakeDefault,
	onSwitchSignIn,
	onRemove,
	isSwitching,
	selectable,
	hideEmails,
	pool,
	onPoolChange,
}: {
	account: UsageAccount;
	onMakeDefault: (() => void) | null;
	onSwitchSignIn: () => void;
	onRemove: () => void;
	isSwitching: boolean;
	/** True when the agent has several accounts, so the cards read as a
	 * radio group: the default gets a check + accent border, the rest get a
	 * selectable circle. */
	selectable: boolean;
	/** Replaces account emails so screenshots do not retain identifying pixels. */
	hideEmails: boolean;
	/** The pool this account can be in; null when its provider has none. */
	pool: AccountPool | null;
	onPoolChange: (pool: AccountPool) => void;
}) {
	const { t } = useLingui();
	const actions = accountActions(account);
	const folder = account.selection ?? "";
	const leftOut = pool?.leftOut.includes(folder) ?? false;
	const credits = creditsLine(account);
	const { copyToClipboard, copied } = useCopyToClipboard();
	const expiredCommand =
		account.status === "token_expired"
			? isManagedAgent(account.agent)
				? switchSignInCommand(account as UsageAccount & { agent: ManagedAgent })
				: READ_ONLY_LOGIN_COMMANDS[account.agent]
			: null;
	return (
		<div
			className={cn(
				"group rounded-lg border bg-card/40 p-2.5",
				selectable &&
					account.isDefault &&
					"border-primary/60 bg-primary/[0.04] ring-1 ring-primary/40",
			)}
		>
			<div className="flex items-baseline gap-1.5">
				{selectable &&
					(account.isDefault ? (
						<span
							className="shrink-0 self-center"
							title={i18n._(DEFAULT_TITLE)}
						>
							<LuCircleCheck className="size-3.5 text-primary" />
						</span>
					) : (
						<button
							type="button"
							className="shrink-0 self-center text-muted-foreground/50 transition-colors hover:text-primary disabled:pointer-events-none"
							disabled={isSwitching}
							title={t({
								message:
									"Make default: launch new terminals and agents on this account.",
							})}
							onClick={onMakeDefault ?? undefined}
						>
							<LuCircle className="size-3.5" />
						</button>
					))}
				<span
					className={cn(
						"truncate text-xs font-medium transition-[filter]",
						hideEmails && account.email && "select-none blur-[5px]",
					)}
				>
					{hideEmails && account.email ? (
						<Trans>Email hidden</Trans>
					) : (
						(account.email ?? QUOTA_AGENT_LABELS[account.agent])
					)}
				</span>
				{account.plan && (
					<span className="rounded bg-muted px-1 text-[9px] font-medium uppercase tracking-wide text-muted-foreground">
						{account.plan}
					</span>
				)}
				{account.credentialKind === "api_key" && (
					<span className="rounded bg-muted px-1 text-[9px] font-medium uppercase tracking-wide text-muted-foreground">
						<Trans>API</Trans>
					</span>
				)}
				{account.status !== "ok" && account.status !== "token_stale" && (
					<span className="rounded bg-amber-500/15 px-1 text-[9px] font-medium uppercase tracking-wide text-amber-500">
						{account.status === "token_expired" ? (
							<Trans>Sign-in expired</Trans>
						) : account.status === "signed_out" ? (
							<Trans>Signed out</Trans>
						) : (
							<Trans>Unavailable</Trans>
						)}
					</span>
				)}
				{pool && (leftOut || pool.inUse === folder) && (
					<span className="shrink-0 rounded bg-muted px-1 text-[9px] font-medium uppercase tracking-wide text-muted-foreground">
						{leftOut ? <Trans>Not in pool</Trans> : <Trans>In use</Trans>}
					</span>
				)}
				<span className="ml-auto shrink-0 text-[10px] text-muted-foreground">
					{/* Source label always shows — it is the only thing that tells two
					    profiles of the same account apart. */}
					{account.sourceLabel}
				</span>
				{/* The same menu on every card; an action that cannot run here is
				    shown disabled with why, instead of disappearing. */}
				<DropdownMenu modal={false}>
					<DropdownMenuTrigger asChild>
						<Button
							variant="ghost"
							size="icon"
							className="size-4 shrink-0 self-center text-muted-foreground"
							aria-label={t({ message: "Account actions" })}
						>
							<LuEllipsis className="size-3" />
						</Button>
					</DropdownMenuTrigger>
					<DropdownMenuContent align="end" className="max-w-64">
						<AccountMenuItem
							action={actions.switchSignIn}
							agent={account.agent}
							onSelect={onSwitchSignIn}
						>
							<Trans>Switch sign-in…</Trans>
						</AccountMenuItem>
						{pool && (
							<DropdownMenuItem
								disabled={isSwitching}
								onClick={() =>
									onPoolChange({
										...pool,
										leftOut: leftOut
											? pool.leftOut.filter((left) => left !== folder)
											: [...pool.leftOut, folder],
									})
								}
							>
								{leftOut ? (
									<Trans>Put back in pool</Trans>
								) : (
									<Trans>Leave out of pool</Trans>
								)}
							</DropdownMenuItem>
						)}
						<AccountMenuItem
							action={actions.remove}
							agent={account.agent}
							onSelect={onRemove}
							destructive
						>
							<Trans>Remove…</Trans>
						</AccountMenuItem>
					</DropdownMenuContent>
				</DropdownMenu>
			</div>
			{account.credentialKind === "api_key" ? (
				// Pay-per-token billing has no quota windows; point at the
				// provider's own usage page instead.
				<div className="mt-1.5 flex items-center gap-2 text-[11px] text-muted-foreground">
					<span className="truncate">
						<Trans>Billed per token.</Trans>
					</span>
					{isManagedAgent(account.agent) && (
						<a
							href={API_BILLING_LINKS[account.agent].usage}
							target="_blank"
							rel="noopener noreferrer"
							className="ml-auto inline-flex shrink-0 items-center gap-0.5 whitespace-nowrap hover:text-foreground hover:underline"
						>
							<Trans>View usage</Trans>
							<LuExternalLink className="size-2.5" />
						</a>
					)}
				</div>
			) : account.status === "ok" ? (
				<div className="mt-2 flex flex-col gap-1.5">
					{account.windows.map((window) => (
						<QuotaWindowRow key={window.id} window={window} />
					))}
				</div>
			) : account.status === "token_stale" ? (
				<div className="mt-1.5 flex flex-col gap-1.5">
					{account.windows.map((window) => (
						<QuotaWindowRow key={window.id} window={window} />
					))}
					<div className="text-[11px] text-muted-foreground">
						{account.agent === "opencode" ? (
							<Trans>Refreshes when OpenCode next runs.</Trans>
						) : account.agent === "agy" ? (
							account.windows.length > 0 ? (
								<Trans>
									Last reading. Refreshes when Antigravity next runs.
								</Trans>
							) : (
								<Trans>Refreshes when Antigravity next runs.</Trans>
							)
						) : (
							<Trans>Refreshes when Claude Code next runs.</Trans>
						)}
					</div>
				</div>
			) : expiredCommand !== null ? (
				<div className="mt-1.5 flex flex-wrap items-center gap-x-1 gap-y-1 text-[11px] text-muted-foreground">
					<span>
						<Trans>Sign-in expired. Run</Trans>
					</span>
					<button
						type="button"
						className="inline-flex max-w-full items-center gap-1 rounded bg-muted px-1 py-0.5 font-mono text-[10px] text-foreground transition-colors hover:bg-muted/70"
						title={expiredCommand}
						onClick={() =>
							copyToClipboard(expiredCommand).catch(() =>
								toast.error(
									t({
										message: "Copy failed",
									}),
									{ description: expiredCommand },
								),
							)
						}
					>
						<span className="min-w-0 truncate">{expiredCommand}</span>
						{copied ? (
							<LuCheck className="size-2.5 shrink-0 text-green-500" />
						) : (
							<LuCopy className="size-2.5 shrink-0" />
						)}
					</button>
					<span>
						<Trans>in a terminal on this host.</Trans>
					</span>
				</div>
			) : (
				<div className="mt-1.5 text-[11px] text-muted-foreground">
					{account.statusDetail ?? <Trans>Usage unavailable.</Trans>}
				</div>
			)}
			{/* The radio + accent border already mark the default when the cards
			    read as a group; the footer label only carries it for a lone card. */}
			{((!account.isDefault && onMakeDefault !== null) ||
				(!selectable && account.isDefault) ||
				credits) && (
				<div className="mt-2 flex items-center gap-2 border-t pt-1.5">
					{account.isDefault ? (
						!selectable && (
							<span
								className="inline-flex items-center gap-1 text-[10px] font-medium text-primary"
								title={i18n._(DEFAULT_TITLE)}
							>
								<LuCircleCheck className="size-3" />
								<Trans>Default for new agents</Trans>
							</span>
						)
					) : onMakeDefault ? (
						<Button
							variant="outline"
							size="sm"
							className="h-5 rounded px-1.5 text-[10px]"
							disabled={isSwitching}
							title={i18n._(DEFAULT_TITLE)}
							onClick={onMakeDefault}
						>
							<Trans>Make default</Trans>
						</Button>
					) : null}
					{credits && (
						<span className="ml-auto text-[10px] text-muted-foreground tabular-nums">
							{credits}
						</span>
					)}
				</div>
			)}
		</div>
	);
}

/** Quota per provider account, with add, switch and remove (a provider's page). */
export function UsageView({
	hostUrl,
	focusedAccountKey,
	focusedAgent,
	only,
}: {
	hostUrl: string | null;
	focusedAccountKey?: string;
	focusedAgent?: string;
	/** One provider's section; every section when unset. */
	only?: QuotaAgent | "9router";
}) {
	const focusRef = useRef<HTMLDivElement>(null);
	const focusedOnce = useRef<string | null>(null);
	const { t } = useLingui();
	const quotaQuery = useHostUsageQuota(hostUrl);
	const setDefault = useSetDefaultUsageAccount(hostUrl);
	const removeAccount = useRemoveUsageAccount(hostUrl);
	const { poolOf, save: savePool } = useAccountPool(hostUrl);
	const changePool = (pool: AccountPool) =>
		savePool.mutate(pool, {
			onError: (error) => toast.error(errorMessage(error)),
		});
	const isDark = useIsDarkTheme();
	const [isRefreshing, setIsRefreshing] = useState(false);
	const [hideEmails, setHideEmails] = useState(false);
	const [isDialogOpen, setIsDialogOpen] = useState(false);
	const [dialogAgent, setDialogAgent] = useState<ManagedAgent>("claude");
	const [switchTarget, setSwitchTarget] = useState<SwitchSignInTarget | null>(
		null,
	);
	const [removeTarget, setRemoveTarget] = useState<UsageAccount | null>(null);
	const [restartPrompt, setRestartPrompt] =
		useState<RestartSessionsPrompt | null>(null);
	const { countRestartCandidates, restartMutation } =
		useRestartAgentSessions(hostUrl);

	const accounts = dedupeUsageAccounts(quotaQuery.data ?? []);
	useEffect(() => {
		const key = `${hostUrl}:${focusedAgent}:${focusedAccountKey}`;
		if (
			accounts.length > 0 &&
			focusedOnce.current !== key &&
			focusRef.current
		) {
			focusRef.current.scrollIntoView({ block: "center" });
			focusRef.current.focus({ preventScroll: true });
			focusedOnce.current = key;
		}
	}, [hostUrl, focusedAgent, focusedAccountKey, accounts]);
	const isBusy = quotaQuery.isFetching || isRefreshing;

	const showMadeDefaultToast = (
		providerLabel: string,
		accountLabel: string,
	) => {
		toast.success(
			t({
				message: `New ${providerLabel} agents will use ${accountLabel}.`,
			}),
			{
				description: t({
					message: "Relaunch running agents to switch them.",
				}),
			},
		);
	};

	// Running agents keep the previous account (their PTY env froze at
	// spawn) — after a switch, offer to restart them onto the new one. When
	// the host can't be asked, fall back to the plain toast.
	const handleDefaultSwitched = async (
		agent: ManagedAgent,
		accountLabel: string,
	) => {
		const providerLabel = QUOTA_AGENT_LABELS[agent];
		let candidateCount = 0;
		try {
			candidateCount = await countRestartCandidates(agent);
		} catch {
			// Fall through to the plain toast.
		}
		if (candidateCount > 0) {
			setRestartPrompt({
				agent,
				providerLabel,
				accountLabel,
				count: candidateCount,
			});
			return;
		}
		showMadeDefaultToast(providerLabel, accountLabel);
	};

	const makeDefaultAccount = (account: UsageAccount) => {
		if (!isManagedAgent(account.agent)) return;
		const agent = account.agent;
		setDefault.mutate(
			{ agent, selection: account.selection },
			{
				onSuccess: () => {
					void handleDefaultSwitched(
						agent,
						account.email ?? account.sourceLabel,
					);
				},
				onError: (error) => toast.error(errorMessage(error)),
			},
		);
	};

	const declineRestartSessions = () => {
		if (!restartPrompt) return;
		const { providerLabel, accountLabel } = restartPrompt;
		setRestartPrompt(null);
		showMadeDefaultToast(providerLabel, accountLabel);
	};

	const confirmRestartSessions = () => {
		if (!restartPrompt) return;
		const { agent, accountLabel } = restartPrompt;
		setRestartPrompt(null);
		restartMutation.mutate(
			{ agent },
			{
				onSuccess: () => {
					toast.success(
						t({
							message: `Restarting agents on ${accountLabel}.`,
						}),
						{
							description: t({
								message: "Each session resumes where it left off.",
							}),
						},
					);
				},
				onError: (error) => toast.error(errorMessage(error)),
			},
		);
	};

	const openAddAgentAccount = (agent: ManagedAgent) => {
		setDialogAgent(agent);
		setSwitchTarget(null);
		setIsDialogOpen(true);
	};

	const openSwitchSignIn = (account: UsageAccount) => {
		if (!isManagedAgent(account.agent)) return;
		setDialogAgent(account.agent);
		setSwitchTarget({
			agent: account.agent,
			credentialKind: account.credentialKind,
			selection: account.selection,
			label:
				account.selection === null
					? (account.email ?? account.sourceLabel)
					: account.sourceLabel,
		});
		setIsDialogOpen(true);
	};

	return (
		<div className="mx-auto flex min-h-full w-full max-w-5xl flex-col gap-3 px-6 py-4">
			<div className="flex items-center gap-2">
				<span className="ml-auto text-[10px] text-muted-foreground">
					<Trans>Official quota · refreshes every 5 min</Trans>
				</span>
				<Button
					variant="ghost"
					size="sm"
					className="h-6 gap-1 px-1.5 text-[10px] text-muted-foreground"
					aria-pressed={hideEmails}
					onClick={() => setHideEmails((hidden) => !hidden)}
				>
					{hideEmails ? (
						<LuEye className="size-3" />
					) : (
						<LuEyeOff className="size-3" />
					)}
					{hideEmails ? <Trans>Show emails</Trans> : <Trans>Hide emails</Trans>}
				</Button>
				<Button
					variant="ghost"
					size="icon"
					className="size-6"
					disabled={isBusy || !hostUrl}
					onClick={() => {
						setIsRefreshing(true);
						void quotaQuery
							.refresh()
							// A failed refresh keeps the last good data; the next poll retries.
							.catch(() => {})
							.finally(() => setIsRefreshing(false));
					}}
				>
					<LuRefreshCw className={cn("size-3", isBusy && "animate-spin")} />
				</Button>
			</div>

			{/* Sections render before the first quota read lands so Add account is
			    reachable straight away; each shows its own placeholder meanwhile. */}
			{visibleQuotaAgents(accounts)
				.filter((agent) => only === undefined || agent === only)
				.map((agent) => {
					const agentAccounts = accounts.filter(
						(account) => account.agent === agent,
					);
					const icon = getPresetIcon(agent, isDark);
					const pool = poolOf(agent);
					const planAccounts = agentAccounts.filter(
						(account) => account.credentialKind === "subscription",
					);
					return (
						<section key={agent} className="flex flex-col gap-1.5">
							<div className="flex items-center gap-1.5">
								{icon && <img src={icon} alt="" className="size-3.5" />}
								<span className="text-xs font-medium">
									{QUOTA_AGENT_LABELS[agent]}
								</span>
								<AddAccountButton
									agent={agent}
									disabled={!hostUrl}
									onAdd={() => {
										if (isManagedAgent(agent)) openAddAgentAccount(agent);
									}}
								/>
							</div>
							{pool && (pool.enabled || planAccounts.length > 1) && (
								<AccountPoolSetting
									pool={pool}
									isSaving={savePool.isPending}
									onChange={changePool}
								/>
							)}
							{quotaQuery.isPending ? (
								<div className="flex items-center gap-1.5 rounded-lg border border-dashed px-3 py-2 text-[11px] text-muted-foreground">
									<LuRefreshCw className="size-3 animate-spin" />
									<Trans>Reading usage…</Trans>
								</div>
							) : agentAccounts.length === 0 ? (
								<div className="rounded-lg border border-dashed px-3 py-2 text-[11px] text-muted-foreground">
									<Trans>
										No {QUOTA_AGENT_LABELS[agent]} logins on this host. Sign in
										and usage appears here.
									</Trans>
								</div>
							) : (
								<div className="grid gap-2 md:grid-cols-2">
									{agentAccounts.map((account) => (
										<div
											key={account.accountKey}
											ref={
												account.accountKey === focusedAccountKey &&
												(!focusedAgent || account.agent === focusedAgent)
													? focusRef
													: undefined
											}
											tabIndex={-1}
											className={cn(
												"rounded-lg outline-none",
												account.accountKey === focusedAccountKey &&
													(!focusedAgent || account.agent === focusedAgent) &&
													"ring-2 ring-ring ring-offset-2 ring-offset-background",
											)}
										>
											<AccountCard
												account={account}
												onMakeDefault={
													isManagedAgent(account.agent)
														? () => makeDefaultAccount(account)
														: null
												}
												onSwitchSignIn={() => openSwitchSignIn(account)}
												onRemove={() => setRemoveTarget(account)}
												isSwitching={setDefault.isPending || savePool.isPending}
												selectable={
													isManagedAgent(agent) && agentAccounts.length > 1
												}
												hideEmails={hideEmails}
												pool={
													pool?.enabled &&
													account.credentialKind === "subscription"
														? pool
														: null
												}
												onPoolChange={changePool}
											/>
										</div>
									))}
								</div>
							)}
						</section>
					);
				})}

			{(only === undefined || only === "9router") && (
				<NineRouterUsageSection hideEmails={hideEmails} />
			)}

			<RemoveAccountDialog
				account={removeTarget}
				onOpenChange={(open) => {
					if (!open) setRemoveTarget(null);
				}}
				isRemoving={removeAccount.isPending}
				onConfirm={() => {
					if (
						!removeTarget ||
						removeTarget.selection === null ||
						!isManagedAgent(removeTarget.agent)
					)
						return;
					removeAccount.mutate(
						{
							agent: removeTarget.agent,
							selection: removeTarget.selection,
						},
						{
							onSuccess: () => {
								const removedLabel =
									removeTarget.email ?? removeTarget.sourceLabel;
								toast.success(
									t({
										message: `Removed ${removedLabel}.`,
									}),
								);
								setRemoveTarget(null);
							},
							onError: (error) => toast.error(errorMessage(error)),
						},
					);
				}}
			/>

			<RestartSessionsDialog
				prompt={restartPrompt}
				onDecline={declineRestartSessions}
				onConfirm={confirmRestartSessions}
			/>

			<AddAccountDialog
				ownLogin={addsOwnLogin(accounts, dialogAgent)}
				open={isDialogOpen}
				onOpenChange={(open) => {
					setIsDialogOpen(open);
					if (!open) setSwitchTarget(null);
				}}
				agent={dialogAgent}
				switchTarget={switchTarget}
				hostUrl={hostUrl}
				onDefaultSwitched={(agent, accountLabel) => {
					void handleDefaultSwitched(agent, accountLabel);
				}}
				onAccountAdded={() => {
					setIsRefreshing(true);
					void quotaQuery
						.refresh()
						.catch(() => {})
						.finally(() => setIsRefreshing(false));
				}}
			/>
		</div>
	);
}
