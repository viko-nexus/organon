import { describe, expect, test } from "bun:test";
// biome-ignore lint/style/noRestrictedImports: test file needs fs/path for source verification
import { readdirSync, readFileSync, statSync } from "node:fs";
// biome-ignore lint/style/noRestrictedImports: test file needs fs/path for source verification
import { join, relative } from "node:path";
import { useInviteMember } from "../../../hooks/useInviteMember";

const RENDERER = join(import.meta.dir, "../../../../..");
const HIDDEN_LINK =
	/["'`]\/settings\/(mobile|billing|teams|organization|api-keys|integrations)\b/;

/** The hidden pages themselves and the code that hides them. */
const OWNERS = [
	/^routes\/_authenticated\/settings\/(mobile|billing|teams|organization|api-keys|integrations)\//,
	/^routes\/_authenticated\/settings\/layout\.tsx$/,
	/^routes\/_authenticated\/settings\/utils\/settingsSections\//,
	/\.test\.tsx?$/,
	/^routeTree\.gen\.ts$/,
];

/**
 * Links that stay because a local Organon never shows them. Each reason says
 * why; a file that no longer links must leave this list.
 */
const CLOUD_ONLY: Record<string, string> = {
	"components/Paywall/Paywall.tsx":
		"the paywall shows below a paid plan; the local plan is Pro",
	"components/SidebarCardSlot/cards/usePaymentFailedCard/usePaymentFailedCard.ts":
		"shows only when a payment lapsed; the local plan never lapses",
	"routes/_authenticated/settings/environments/components/EnvironmentsSettings/EnvironmentsSettings.tsx":
		"Environments is hidden while cloud workspaces are off",
	"routes/_authenticated/_dashboard/v2-workspace/providers/WorkspaceProvider/components/WorkspaceHostGate/components/CloudUsageStoppingBanner/CloudUsageStoppingBanner.tsx":
		"cloud workspaces only",
	"routes/_authenticated/_dashboard/v2-workspace/providers/WorkspaceProvider/components/WorkspaceHostGate/components/CloudUsageRefusedBanner/CloudUsageRefusedBanner.tsx":
		"cloud workspaces only",
	"routes/_authenticated/components/CreateEnvironmentFlow/CreateEnvironmentFlow.tsx":
		"cloud environments only",
	"routes/_authenticated/components/DashboardNewWorkspaceModal/components/NewWorkspaceScreen/NewWorkspaceScreen.tsx":
		"the cloud workspace refusal toast",
	"routes/_authenticated/components/DashboardNewWorkspaceModal/components/DashboardNewWorkspaceForm/PromptGroup/hooks/useSubmitWorkspace/useSubmitWorkspace.ts":
		"the cloud workspace refusal toast",
	"routes/_authenticated/components/DashboardNewWorkspaceModal/components/DashboardNewWorkspaceForm/PromptGroup/components/ProjectPickerPill/ProjectPickerPill.tsx":
		"Connect GitHub is offered for the cloud host only",
	"routes/_authenticated/_dashboard/tasks/components/TasksView/components/LinearCTA/LinearCTA.tsx":
		"Linear shows when the task tracker is Linear (Organon's is its own) or a channel has a Linear project, which only the cloud API answers",
};

function sourceFiles(dir: string): string[] {
	return readdirSync(dir).flatMap((name) => {
		const path = join(dir, name);
		if (statSync(path).isDirectory()) return sourceFiles(path);
		return /\.(ts|tsx)$/.test(name) ? [path] : [];
	});
}

const sources = sourceFiles(RENDERER).map((path) => ({
	path: relative(RENDERER, path),
	text: readFileSync(path, "utf8"),
}));

describe("links to the hidden cloud account pages", () => {
	const linking = sources
		.filter(({ path }) => !OWNERS.some((owner) => owner.test(path)))
		.filter(({ text }) => HIDDEN_LINK.test(text))
		.map(({ path }) => path)
		.sort();

	test("appear only where a local Organon never shows them", () => {
		expect(linking.filter((path) => !(path in CLOUD_ONLY))).toEqual([]);
	});

	test("the list of cloud-only links has no stale entry", () => {
		expect(
			Object.keys(CLOUD_ONLY).filter((path) => !linking.includes(path)),
		).toEqual([]);
	});
});

describe("Create organization", () => {
	test("is not offered: it calls the cloud API, and Organon has one local organization", () => {
		const linking = sources
			.map(({ path }) => path)
			.filter(
				(path) =>
					!/^routes\/create-organization\//.test(path) &&
					!/\.test\.tsx?$/.test(path) &&
					path !== "routeTree.gen.ts" &&
					// The guard for a session with no organization; the local API always has one.
					path !== "routes/_authenticated/layout.tsx",
			)
			.filter((path) =>
				/["'`]\/create-organization\b/.test(
					sources.find((source) => source.path === path)?.text ?? "",
				),
			);
		expect(linking).toEqual([]);
	});
});

describe("Invite member", () => {
	test("is not offered: the local API answers invitations with 404, and Organon has one member", () => {
		const offering = sources
			.filter(({ path }) => !/\.test\.tsx?$/.test(path))
			.filter(({ text }) =>
				/useInviteMemberDialogStore|organization\.inviteMember\b/.test(text),
			)
			.map(({ path }) => path);
		// Share popovers of pages and cloud workspaces, which only the cloud API serves.
		expect(offering).toEqual([
			"routes/_authenticated/_dashboard/hooks/useShareDirectory/useShareDirectory.ts",
		]);
		// Every "Invite member" item shows only when this returns an action.
		expect(useInviteMember()).toBeUndefined();
	});
});
