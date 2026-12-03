import { useLingui } from "@lingui/react/macro";
import { FEATURE_FLAGS } from "@organon/shared/constants";
import { PiChatsCircle, PiClockClockwise } from "react-icons/pi";
import { TbGitPullRequest, TbNote, TbSmartHome } from "react-icons/tb";
import { VscExtensions } from "react-icons/vsc";
import { UpdatesPill } from "renderer/components/UpdatesPill";
import { useFeatureFlagEnabled } from "renderer/lib/feature-flags";
import { OrganonAnywhereButton } from "renderer/routes/_authenticated/_dashboard/components/OrganonAnywhereButton";
import { QuotaRings } from "renderer/routes/_authenticated/_dashboard/components/QuotaRings";
import { RailButton } from "renderer/routes/_authenticated/_dashboard/components/RailButton";
import { OrganizationDropdown } from "renderer/routes/_authenticated/_dashboard/components/TopBar/components/OrganizationDropdown";
import { useDashboardNavigation } from "renderer/routes/_authenticated/_dashboard/hooks/useDashboardNavigation";
import { useFailedAutomations } from "renderer/routes/_authenticated/_dashboard/hooks/useFailedAutomations";
import { RailMoreMenu } from "./components/RailMoreMenu";
import { SolarCheckCircleIcon } from "./components/SolarCheckCircleIcon";

export const NAVIGATION_RAIL_WIDTH = 52;

/** The window's left column: one icon per section, with updates and the account at the foot. */
export function NavigationRail() {
	const { t } = useLingui();
	const navigation = useDashboardNavigation();
	const isChannelsEnabled =
		useFeatureFlagEnabled(FEATURE_FLAGS.CHANNELS) === true;
	const isPluginsEnabled = useFeatureFlagEnabled(FEATURE_FLAGS.PLUGINS);
	const { myFailedCount } = useFailedAutomations();

	return (
		<nav
			aria-label={t({ message: "Sections" })}
			className="flex shrink-0 flex-col items-center gap-1.5 pt-1"
			style={{ width: NAVIGATION_RAIL_WIDTH }}
		>
			<RailButton
				label={t({ message: "Home" })}
				icon={TbSmartHome}
				isActive={navigation.isHomeOpen}
				onClick={navigation.openHome}
			/>
			{isChannelsEnabled && (
				<RailButton
					label={t({ message: "Chat" })}
					icon={PiChatsCircle}
					isIconFilled
					isActive={navigation.isChannelsOpen}
					onClick={navigation.openChannels}
				/>
			)}
			<RailButton
				label={t({ message: "Pages" })}
				icon={TbNote}
				isActive={navigation.isPagesOpen}
				onClick={navigation.openPages}
			/>
			{isPluginsEnabled && (
				<RailButton
					label={t({ message: "Plugins" })}
					icon={VscExtensions}
					isIconFilled
					isActive={navigation.isPluginsOpen}
					onClick={navigation.openPlugins}
				/>
			)}
			<RailButton
				label={
					myFailedCount > 0
						? t({ message: `Automations (${myFailedCount} failing)` })
						: t({ message: "Automations" })
				}
				icon={PiClockClockwise}
				isIconFilled
				isActive={navigation.isAutomationsOpen}
				onClick={
					myFailedCount > 0
						? navigation.openFailedAutomations
						: navigation.openAutomations
				}
				badge={
					myFailedCount > 0 ? (
						<span
							aria-hidden="true"
							className="absolute top-2 right-2 size-1.5 rounded-full bg-red-500"
						/>
					) : undefined
				}
			/>
			<RailButton
				label={t({ message: "Tasks" })}
				icon={SolarCheckCircleIcon}
				isActive={navigation.isTasksOpen}
				onClick={navigation.openTasks}
			/>
			<RailButton
				label={t({ message: "Pull requests" })}
				icon={TbGitPullRequest}
				isActive={navigation.isPullRequestsOpen}
				onClick={navigation.openPullRequests}
			/>
			<RailMoreMenu />
			<div className="mt-auto flex w-full shrink-0 flex-col items-center gap-1.5 border-t border-border bg-muted/30 py-2">
				<QuotaRings hoverCardSide="right" />
				<OrganonAnywhereButton variant="rail" />
				<UpdatesPill isCollapsed />
				<OrganizationDropdown variant="rail" />
			</div>
		</nav>
	);
}
