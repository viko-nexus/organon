import { msg } from "@lingui/core/macro";
import { HiOutlineChartBar, HiOutlineCpuChip } from "react-icons/hi2";
import {
	getUsageLastSection,
	usageSectionPath,
} from "renderer/routes/_authenticated/_dashboard/usage/utils/usageLastSection";
import type { Command } from "../../core/types";

/**
 * Provided by the actions module (ordering within the Actions section).
 * Opens the Usage page (a dashboard page since phase 22) in one step,
 * reopening whichever section (token usage / machine resources) was
 * visited last, as the sidebar's Usage button does.
 */
export const openUsageCommand: Command = {
	id: "usage.open",
	title: msg({ message: "Usage" }),
	section: "actions",
	icon: HiOutlineChartBar,
	keywords: [
		"usage",
		"tokens",
		"spend",
		"cost",
		"quota",
		"plan",
		"billing",
		"claude",
		"codex",
		"model",
	],
	run: (context) => context.navigate(usageSectionPath(getUsageLastSection())),
};

/**
 * Provided by the actions module (ordering within the Actions section); the
 * CHECK_RESOURCES hotkey and the native "Resources" menu item navigate to the
 * same page.
 */
export const checkResourcesCommand: Command = {
	id: "resources.check",
	title: msg({
		message: "Check resources",
	}),
	section: "actions",
	icon: HiOutlineCpuChip,
	hotkeyId: "CHECK_RESOURCES",
	keywords: [
		"resources",
		"memory",
		"cpu",
		"ram",
		"usage",
		"performance",
		"monitor",
		"activity",
		"processes",
	],
	run: (context) => context.navigate("/usage/resources"),
};
