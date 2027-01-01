// The canned answers of the fixture host. Shapes follow host-service's router
// types and the local API's procedures.ts; values are fixed so output is too.

export const ORG_ID = "00000000-0000-4000-8000-000000000001";
export const HOST_ID = "host-golden";
const USER_ID = "00000000-0000-4000-8000-000000000002";
const PROJECT_ID = "00000000-0000-4000-8000-000000000003";
export const WORKSPACE_ID = "00000000-0000-4000-8000-000000000004";
const CREATED = new Date("2026-01-01T00:00:00.000Z");

const organization = {
	id: ORG_ID,
	name: "Golden Org",
	slug: "golden",
	logo: null,
	createdAt: CREATED,
	metadata: null,
	stripeCustomerId: null,
	allowedDomains: [],
	taskTracker: "organon",
};

const user = {
	id: USER_ID,
	name: "Golden User",
	email: "golden@example.test",
	emailVerified: true,
	image: null,
	createdAt: CREATED,
	updatedAt: CREATED,
	onboardedAt: null,
	deletionRequestedAt: null,
	locale: null,
};

const workspace = {
	id: WORKSPACE_ID,
	organizationId: ORG_ID,
	projectId: PROJECT_ID,
	hostId: HOST_ID,
	name: "fix-tests",
	branch: "fix-tests",
	type: "worktree",
	createdByUserId: USER_ID,
	taskId: null,
	createdAt: CREATED,
	updatedAt: CREATED,
	tags: ["golden"],
	worktreePath: "/work/golden/fix-tests",
	worktreeExists: true,
	projectName: "golden",
	lastActivityAt: null,
	archivedAt: null,
	archiveReason: null,
};

export const LOCAL_API_PROCEDURES: Record<string, unknown> = {
	"user.me": user,
	"user.myOrganization": organization,
	"user.myOrganizations": [organization],
	"organization.listMembers": [
		{
			id: "00000000-0000-4000-8000-000000000005",
			role: "owner",
			createdAt: CREATED,
			userId: USER_ID,
			user: {
				id: USER_ID,
				name: user.name,
				email: user.email,
				image: null,
				deletionRequestedAt: null,
			},
		},
	],
	"host.list": [{ id: HOST_ID, name: "golden-mac", online: true }],
	// The list row of the Rust host's automations/mod.rs (with_schedule): no prompt.
	"automation.list": [
		{
			id: "00000000-0000-4000-8000-000000000006",
			organizationId: ORG_ID,
			ownerUserId: USER_ID,
			name: "Morning review",
			agent: "claude",
			targetHostId: HOST_ID,
			v2ProjectId: PROJECT_ID,
			v2WorkspaceId: null,
			cloudWorkspaceId: null,
			environmentId: null,
			tags: ["automation"],
			group: "daily",
			continueAgentSession: false,
			reuseWorkspace: false,
			machineSize: null,
			enabled: true,
			archivedAt: null,
			createdAt: CREATED,
			updatedAt: CREATED,
			rrule: "FREQ=DAILY;BYHOUR=9;BYMINUTE=0",
			dtstart: CREATED,
			timezone: "UTC",
			nextRunAt: new Date("2026-01-02T09:00:00.000Z"),
			triggerCount: 1,
			scheduleText: "Daily at 9:00 AM",
		},
	],
};

export const HOST_PROCEDURES: Record<string, unknown> = {
	"health.check": {
		status: "ok",
		pid: 4242,
		version: "1.0.0",
		installSource: "unknown",
		cloudRegistered: false,
		registrationError: null,
	},
	"project.list": [
		{
			id: PROJECT_ID,
			tagSettings: [],
			name: "golden",
			repoPath: "/work/golden",
			repoOwner: "example",
			repoName: "golden",
			repoUrl: "https://example.test/example/golden",
			worktreeBaseDir: null,
			icon: null,
			color: null,
			createdAt: CREATED,
			updatedAt: CREATED,
		},
	],
	"workspace.list": [workspace],
	"terminal.list": {
		sessions: [
			{
				terminalId: "term-1",
				workspaceId: WORKSPACE_ID,
				title: "claude",
				attached: true,
				createdAt: CREATED,
			},
		],
	},
	"terminalAgents.list": [
		{
			terminalId: "term-1",
			workspaceId: WORKSPACE_ID,
			agentId: "claude",
			lastEventType: "Stop",
		},
	],
	"panes.list": {
		paneId: null,
		tabId: null,
		layout: {
			activeTabId: "tab-1",
			tabs: [
				{
					id: "tab-1",
					title: null,
					active: true,
					activePaneId: "pane-1",
					layout: {
						type: "split",
						direction: "row",
						ratio: 0.5,
						first: { type: "pane", paneId: "pane-1" },
						second: { type: "pane", paneId: "pane-2" },
					},
					panes: [
						{
							id: "pane-1",
							kind: "terminal",
							title: null,
							terminalId: "term-1",
							active: true,
							terminalTitle: "claude",
							agent: { id: "claude", state: "idle" },
						},
						{
							id: "pane-2",
							kind: "browser",
							title: "Docs",
							terminalId: null,
							active: false,
							browser: { url: "http://localhost:3000/" },
						},
					],
				},
			],
		},
	},
	"sessions.list": [
		{
			sessionId: "session-1",
			harness: "claude",
			status: "idle",
			live: false,
			title: "Fix the tests",
		},
	],
	"settings.agentConfigs.list": [
		{
			id: "00000000-0000-4000-8000-000000000006",
			label: "Claude",
			presetId: "claude",
			command: "claude",
		},
	],
	"workspaceCreation.listProjectWorktrees": {
		worktrees: [
			{
				branch: "main",
				path: "/work/golden",
				isMainWorktree: true,
				hasWorkspace: false,
				workspaceId: null,
			},
			{
				branch: "fix-tests",
				path: "/work/golden/fix-tests",
				isMainWorktree: false,
				hasWorkspace: true,
				workspaceId: WORKSPACE_ID,
			},
		],
	},
	"browser.list": {
		panes: [
			{
				paneId: "pane-2",
				url: "http://localhost:3000/",
				title: "Docs",
				loaded: true,
			},
		],
	},
	"skillLibrary.list": {
		skills: [
			{
				slug: "review-diff",
				revision: 2,
				path: "/work/.skills/review-diff/2",
				description: "Use when reviewing a diff before a PR",
				problem: null,
			},
		],
	},
	"terminal.snapshot": {
		terminalId: "term-1",
		cols: 80,
		rows: 24,
		text: "$ bun test\n 3 pass\n 0 fail\n$",
	},
	"settings.branchPrefix.get": { mode: "none", customPrefix: null },
	"settings.worktreeLocation.get": {
		worktreeBaseDir: null,
		defaultWorktreeBaseDir: "/work/.worktrees",
	},
};
