import { useLingui } from "@lingui/react/macro";
import type {
	ComposerMentionEntry,
	ComposerMentionProvider,
} from "@organon/chat-ui/PromptInput";
import { useMemo } from "react";
import { HiOutlineComputerDesktop, HiOutlineServer } from "react-icons/hi2";
import { LuBox } from "react-icons/lu";
import { ProjectThumbnail } from "renderer/routes/_authenticated/components/ProjectThumbnail";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import { useWorkspaceHostOptions } from "../../../DashboardNewWorkspaceForm/components/DevicePicker/hooks/useWorkspaceHostOptions";
import type { ProjectOption } from "../../../DashboardNewWorkspaceForm/PromptGroup/types";

const SETTING_MENTION_TRIGGER = "#";

interface UseWorkspaceSettingMentionProvidersOptions {
	projects: ProjectOption[];
	onSelectProject: (projectId: string | null) => void;
	onSelectHostId: (hostId: string | null) => void;
}

export function useWorkspaceSettingMentionProviders({
	projects,
	onSelectProject,
	onSelectHostId,
}: UseWorkspaceSettingMentionProvidersOptions): ComposerMentionProvider[] {
	const { t } = useLingui();
	const { machineId } = useLocalHostService();
	const { currentDeviceName, otherHosts } = useWorkspaceHostOptions();

	return useMemo(() => {
		const staticProvider = (
			provider: Omit<ComposerMentionProvider, "trigger" | "source">,
			entries: ComposerMentionEntry[],
		): ComposerMentionProvider => ({
			...provider,
			trigger: SETTING_MENTION_TRIGGER,
			source: { kind: "static", load: () => entries },
		});

		const projectKeywords = [t({ message: "project" }), "project"];
		const hostKeywords = [t({ message: "host" }), "host"];
		return [
			staticProvider(
				{
					id: "workspace-projects",
					title: t({ message: "Project" }),
					priority: 1,
				},
				[
					...projects.map((project) => ({
						id: `project:${project.id}`,
						label: project.name,
						keywords: projectKeywords,
						icon: (
							<ProjectThumbnail
								projectName={project.name}
								iconUrl={project.iconUrl}
							/>
						),
						select: () => onSelectProject(project.id),
					})),
					{
						id: "project:none",
						label: t({ message: "No project" }),
						keywords: projectKeywords,
						icon: <LuBox className="size-4" />,
						select: () => onSelectProject(null),
					},
				],
			),
			staticProvider(
				{ id: "workspace-hosts", title: t({ message: "Host" }), priority: 2 },
				[
					{
						id: "host:local",
						label: t({ message: "Local Device" }),
						description: currentDeviceName ?? undefined,
						keywords: hostKeywords,
						icon: <HiOutlineComputerDesktop className="size-4" />,
						select: () => onSelectHostId(machineId),
					},
					...otherHosts.map((host) => ({
						id: `host:${host.id}`,
						label: host.name,
						description: host.isOnline ? undefined : t({ message: "offline" }),
						keywords: hostKeywords,
						icon: <HiOutlineServer className="size-4" />,
						select: () => onSelectHostId(host.id),
					})),
				],
			),
		];
	}, [
		t,
		projects,
		onSelectProject,
		onSelectHostId,
		machineId,
		currentDeviceName,
		otherHosts,
	]);
}
