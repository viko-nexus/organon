import type { BrowserWindow } from "electron";
import { router } from "..";
import { createAttachmentsRouter } from "./attachments";
import { createAuthRouter } from "./auth";
import { createAutoUpdateRouter } from "./auto-update";
import { createBrowserRouter } from "./browser/browser";
import { createBrowserHistoryRouter } from "./browser-history";
import { createDeviceRouter } from "./device";
import { createDictationRouter } from "./dictation";
import { createDocumentPreviewRouter } from "./document-preview";
import { createDownloadsRouter } from "./downloads";
import { createExternalRouter } from "./external";
import { createFeatureEventsRouter } from "./feature-events";
import { createGithubStarRouter } from "./github-star";
import { createHostServiceCoordinatorRouter } from "./host-service-coordinator";
import { createKeyboardLayoutRouter } from "./keyboardLayout";
import { createLinkBrowserRouter } from "./link-browser";
import { createMailRouter } from "./mail";
import { createMenuRouter } from "./menu";
import { createMessagesRouter } from "./messages";
import { createMigrationRouter } from "./migration";
import { createNineRouterRouter } from "./nine-router";
import { createNotificationsRouter } from "./notifications";
import { createPaneLayoutRouter } from "./pane-layout/pane-layout";
import { createPermissionsRouter } from "./permissions";
import { createPluginsRouter } from "./plugins";
import { createPortForwardsRouter } from "./port-forwards";
import { createProjectFoldersRouter } from "./project-folders";
import { createRemoteAccessRouter } from "./remote-access";
import { createResourceGuardRouter } from "./resource-guard";
import { createResourceMetricsRouter } from "./resource-metrics";
import { createRingtoneRouter } from "./ringtone";
import { createScreenshotsRouter } from "./screenshots";
import { createServersRouter } from "./servers";
import { createSettingsRouter } from "./settings";
import { createSystemRouter } from "./system";
import { createTerminalRouter } from "./terminal";
import { createUiStateRouter } from "./ui-state";
import { createViewerGithubRouter } from "./viewer-github";
import { createWindowRouter } from "./window";

export const createAppRouter = (getWindow: () => BrowserWindow | null) => {
	return router({
		attachments: createAttachmentsRouter(),
		browser: createBrowserRouter(),
		browserHistory: createBrowserHistoryRouter(),
		projectFolders: createProjectFoldersRouter(),
		downloads: createDownloadsRouter(),
		screenshots: createScreenshotsRouter(),
		auth: createAuthRouter(),
		autoUpdate: createAutoUpdateRouter(),
		window: createWindowRouter(),
		viewerGithub: createViewerGithubRouter(),
		terminal: createTerminalRouter(),
		notifications: createNotificationsRouter(getWindow),
		paneLayout: createPaneLayoutRouter(),
		permissions: createPermissionsRouter(),
		plugins: createPluginsRouter(),
		portForwards: createPortForwardsRouter(),
		remoteAccess: createRemoteAccessRouter(),
		resourceMetrics: createResourceMetricsRouter(),
		mail: createMailRouter(),
		nineRouter: createNineRouterRouter(),
		servers: createServersRouter(),
		resourceGuard: createResourceGuardRouter(),
		linkBrowser: createLinkBrowserRouter(),
		menu: createMenuRouter(),
		messages: createMessagesRouter(),
		external: createExternalRouter(),
		documentPreview: createDocumentPreviewRouter(getWindow),
		githubStar: createGithubStarRouter(),
		settings: createSettingsRouter(),
		system: createSystemRouter(),
		device: createDeviceRouter(),
		dictation: createDictationRouter(),
		uiState: createUiStateRouter(),
		ringtone: createRingtoneRouter(getWindow),
		hostServiceCoordinator: createHostServiceCoordinatorRouter(),
		keyboardLayout: createKeyboardLayoutRouter(),
		featureEvents: createFeatureEventsRouter(),
		migration: createMigrationRouter(),
	});
};

export type AppRouter = ReturnType<typeof createAppRouter>;
