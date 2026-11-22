import type { LocalIdentity } from "./identity";

export type ProcedureType = "query" | "mutation";

export interface LocalProcedure {
	type: ProcedureType;
	resolve: (input: unknown) => unknown;
}

/**
 * The cloud procedures the desktop and host service call in local use (the
 * phase 1 baseline found 18), answered for the one local user and
 * organization. Any other path is unknown to the local router and fails
 * with tRPC's NOT_FOUND, which callers already treat as unavailable.
 */
export function createLocalProcedures(
	identity: LocalIdentity,
	apiUrl: string,
	persist: () => void = () => {},
	extra: Record<string, LocalProcedure> = {},
): Record<string, LocalProcedure> {
	const createdAt = new Date(identity.createdAt);
	const organization = {
		id: identity.organizationId,
		name: identity.organizationName,
		slug: identity.organizationSlug,
		logo: null,
		createdAt,
		metadata: null,
		stripeCustomerId: null,
		allowedDomains: [] as string[],
		taskTracker: "organon",
	};
	const user = () => ({
		id: identity.userId,
		name: identity.userName,
		email: identity.userEmail,
		emailVerified: true,
		image: identity.userImage ?? null,
		createdAt,
		updatedAt: createdAt,
		onboardedAt: identity.onboardedAt ? new Date(identity.onboardedAt) : null,
		deletionRequestedAt: null,
		locale: identity.locale ?? null,
	});
	const member = () => ({
		id: identity.memberId,
		role: "owner",
		createdAt,
		userId: identity.userId,
		user: {
			id: identity.userId,
			name: identity.userName,
			email: identity.userEmail,
			image: identity.userImage ?? null,
			deletionRequestedAt: null,
		},
	});
	const query = (resolve: (input: unknown) => unknown): LocalProcedure => ({
		type: "query",
		resolve,
	});
	const mutation = (resolve: (input: unknown) => unknown): LocalProcedure => ({
		type: "mutation",
		resolve,
	});

	return {
		"user.me": query(() => user()),
		"user.myOrganization": query(() => organization),
		"user.myOrganizations": query(() => [organization]),
		"organization.list": query(() => [
			{
				id: organization.id,
				name: organization.name,
				slug: organization.slug,
				logo: null,
				taskTracker: organization.taskTracker,
			},
		]),
		"organization.getByIdFromJwt": query(() => ({
			id: organization.id,
			name: organization.name,
			slug: organization.slug,
			taskTracker: organization.taskTracker,
		})),
		"organization.listMembers": query(() => [member()]),
		"userSettings.get": query(() => ({
			experimentalChat: identity.experimentalChat ?? false,
		})),
		"userSettings.update": mutation((input) => {
			const change = (input ?? {}) as { experimentalChat?: unknown };
			if (typeof change.experimentalChat === "boolean") {
				identity.experimentalChat = change.experimentalChat;
				persist();
			}
			return { experimentalChat: identity.experimentalChat ?? false };
		}),
		"user.updateLocale": mutation((input) => {
			const { locale } = (input ?? {}) as { locale?: unknown };
			identity.locale = typeof locale === "string" ? locale : null;
			persist();
			return { success: true };
		}),
		"user.completeOnboarding": mutation(() => {
			identity.onboardedAt ??= new Date().toISOString();
			persist();
			return user();
		}),
		"billing.activePlan": query(() => ({
			organizationId: organization.id,
			plan: "pro",
			autumnPlanId: null,
			planTier: "pro",
			status: "active",
			cancelAt: null,
			scheduledPlanId: null,
			scheduledAt: null,
			periodStart: null,
			periodEnd: null,
			billingInterval: "monthly",
			lapsed: false,
			billingProvider: "none",
		})),
		"host.roster": query(() => []),
		"host.listMembers": query(() => []),
		"host.relayEndpoint": query(() => ({ url: apiUrl })),
		"page.listPaginated": query(() => ({ items: [], nextCursor: null })),
		"automation.list": query(() => []),
		"automation.latestRuns": query(() => []),
		"integration.connectionStatus": query(() => ({})),
		"plugins.list": query(() => []),
		"leaderboard.me": query(() => null),
		"v2Project.findByGitHubRemote": query(() => null),
		"analytics.captureEvent": mutation(() => null),
		"v2Workspace.trackCreated": mutation(() => null),
		...extra,
	};
}
