import { Trans, useLingui } from "@lingui/react/macro";
import { Label } from "@organon/ui/label";
import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useId, useState } from "react";
import { LuChevronDown, LuChevronRight } from "react-icons/lu";
import {
	PROJECT_ICON_NONE,
	resolveProjectIconUrl,
} from "renderer/hooks/host-projects/resolveProjectIconUrl";
import type { HostProjectItem } from "renderer/hooks/host-projects/useHostProjects";
import {
	getHostServiceClientByUrl,
	type HostServiceClient,
} from "renderer/lib/host-service-client";
import { ProjectThumbnail } from "renderer/routes/_authenticated/components/ProjectThumbnail";
import { useSettingsSearchQuery } from "renderer/stores/settings-state";
import {
	HostSelect,
	type HostSelectOption,
} from "../../../../../../components/HostSelect";
import { SettingsRow } from "../../../../../../components/SettingsRow";
import { SettingsSection } from "../../../../../../components/SettingsSection";
import { BranchPrefixSection } from "../BranchPrefixSection";
import { IconUploadField } from "../IconUploadField";
import { NameSection } from "../NameSection";
import { NamingInstructionsSection } from "../NamingInstructionsSection";
import { RepositorySection } from "../RepositorySection";
import { SparseCheckoutSection } from "../SparseCheckoutSection";
import { WorktreeLocationSection } from "../WorktreeLocationSection";
import { advancedOpensByDefault } from "./advancedSettings";

type HostProjectRow = Awaited<
	ReturnType<HostServiceClient["project"]["get"]["query"]>
>;

interface V2ProjectSettingsBodyProps {
	projectId: string;
	project: HostProjectItem;
	hostProject: HostProjectRow | null | undefined;
	targetHostUrl: string | null;
	targetHostId: string | null;
	targetHostName: string;
	isRemoteTarget: boolean;
	isHostOnline: boolean;
	hostOptions: HostSelectOption[];
	onHostChange: (hostId: string) => void;
	onHostProjectChanged: () => unknown;
	locationSection: ReactNode;
	scriptsEditor: ReactNode;
	dangerZone: ReactNode;
	/** A `?focus=` deep link; one into Advanced opens it. */
	focusField?: string | null;
}

export function V2ProjectSettingsBody({
	projectId,
	project,
	hostProject,
	targetHostUrl,
	targetHostId,
	targetHostName,
	isRemoteTarget,
	isHostOnline,
	hostOptions,
	onHostChange,
	onHostProjectChanged,
	locationSection,
	scriptsEditor,
	dangerZone,
	focusField = null,
}: V2ProjectSettingsBodyProps) {
	const { t } = useLingui();
	// Icons are per-host. Prefer the targeted host's row — the one the picker
	// writes to — falling back to the merged fan-out value only while it loads
	// (same rule as Name). Custom icon wins; else the GitHub owner avatar.
	const projectIcon = hostProject ? hostProject.icon : project.icon;
	const iconUrl = resolveProjectIconUrl({
		icon: projectIcon,
		repoOwner: project.repoOwner,
	});
	// Accent color follows the same per-host precedence as the icon.
	const projectColor = hostProject ? hostProject.color : project.color;
	// Advanced starts open when it holds a custom value, a search matches it,
	// or a deep link points into it; a click overrides that for this project.
	const searchQuery = useSettingsSearchQuery();
	// The host-wide branch prefix, the default a project prefix is measured
	// against; same query as Settings > Git.
	const hostBranchPrefixQuery = useQuery({
		queryKey: ["host-branch-prefix", targetHostUrl] as const,
		enabled: !!targetHostUrl && isHostOnline,
		queryFn: () => {
			if (!targetHostUrl) throw new Error("Host service unavailable");
			return getHostServiceClientByUrl(
				targetHostUrl,
			).settings.branchPrefix.get.query();
		},
	});
	const advancedId = useId();
	const [advancedToggle, setAdvancedToggle] = useState<{
		projectId: string;
		open: boolean;
	} | null>(null);
	const isAdvancedOpen =
		advancedToggle?.projectId === projectId
			? advancedToggle.open
			: advancedOpensByDefault({
					project: hostProject,
					hostBranchPrefix: hostBranchPrefixQuery.data,
					searchQuery,
					focusField,
				});
	const canRename = Boolean(
		targetHostUrl && targetHostId && project.hostIds.includes(targetHostId),
	);

	return (
		<div className="p-6 max-w-4xl w-full mx-auto select-text">
			<header className="mb-8 flex items-center justify-between gap-4">
				<div className="flex min-w-0 items-center gap-3">
					<ProjectThumbnail
						projectName={project.name}
						iconUrl={iconUrl}
						color={projectColor}
					/>
					<h2 className="truncate text-xl font-semibold">{project.name}</h2>
				</div>
				{hostOptions.length > 1 && targetHostId ? (
					<HostSelect
						value={targetHostId}
						options={hostOptions}
						onValueChange={onHostChange}
					/>
				) : null}
			</header>

			<div className="space-y-10">
				<SettingsSection
					title={t({
						message: "General",
					})}
				>
					<SettingsRow label={t({ message: "Name" })} htmlFor="project-name">
						<NameSection
							projectId={projectId}
							// The targeted host's own name, not the cross-host merged
							// one — the rename commits to that host, so a newer name
							// from another replica must not seed (and overwrite) it.
							currentName={hostProject?.name ?? project.name}
							hostUrl={targetHostUrl}
							canRename={canRename}
							onRenamed={() => onHostProjectChanged()}
						/>
					</SettingsRow>
					<SettingsRow
						label={t({ message: "Icon" })}
						hint={t({
							message:
								"Pick an icon and a color, or upload a custom image. Defaults to the linked GitHub owner's avatar.",
						})}
					>
						<IconUploadField
							projectId={projectId}
							projectName={project.name}
							hostUrl={targetHostUrl}
							iconUrl={iconUrl}
							hasCustomIcon={Boolean(
								projectIcon && projectIcon !== PROJECT_ICON_NONE,
							)}
							isIconRemoved={projectIcon === PROJECT_ICON_NONE}
							color={projectColor}
						/>
					</SettingsRow>
					<SettingsRow
						label={t({
							message: "Location",
						})}
					>
						{locationSection}
					</SettingsRow>
					<SettingsRow
						label={t({
							message: "Repository",
						})}
						htmlFor="project-repo"
					>
						<RepositorySection repoUrl={project.repoUrl} />
					</SettingsRow>
				</SettingsSection>

				<section className="space-y-3">
					<button
						type="button"
						aria-controls={advancedId}
						aria-expanded={isAdvancedOpen}
						onClick={() =>
							setAdvancedToggle({ projectId, open: !isAdvancedOpen })
						}
						className="flex w-full items-start gap-2 rounded-sm text-left"
					>
						{isAdvancedOpen ? (
							<LuChevronDown className="mt-1 size-4 shrink-0" />
						) : (
							<LuChevronRight className="mt-1 size-4 shrink-0" />
						)}
						<span className="min-w-0">
							<span className="block text-base font-semibold">
								<Trans>Advanced</Trans>
							</span>
							<span className="mt-0.5 block text-xs text-muted-foreground">
								<Trans>
									Branch prefix, naming instructions, worktrees and sparse
									checkout.
								</Trans>
							</span>
						</span>
					</button>
					{isAdvancedOpen ? (
						<div id={advancedId}>
							{targetHostUrl && hostProject && (
								<SettingsRow
									label={t({
										message: "Branch prefix",
									})}
									hint={t({
										message:
											"Namespace new branches for this project. Defaults to the host-wide Git setting.",
									})}
								>
									<BranchPrefixSection
										projectId={projectId}
										hostUrl={targetHostUrl}
										mode={hostProject.branchPrefixMode ?? null}
										customPrefix={hostProject.branchPrefixCustom ?? null}
										onChanged={() => onHostProjectChanged()}
									/>
								</SettingsRow>
							)}
							{targetHostUrl && hostProject && (
								<NamingInstructionsSection
									// Remount per project AND per target host: the editor holds
									// draft text and pending-save state that must not carry
									// across either boundary (same rule as SparseCheckoutSection).
									key={`${projectId}:${targetHostId}`}
									projectId={projectId}
									hostUrl={targetHostUrl}
									// Hosts older than this setting omit the field entirely.
									instructions={hostProject.namingInstructions ?? null}
									onChanged={() => onHostProjectChanged()}
								/>
							)}
							<SettingsRow
								label={t({
									message: "Worktrees",
								})}
								hint={t({
									message:
										"Base directory for new worktree workspaces on this host.",
								})}
							>
								<WorktreeLocationSection
									projectId={projectId}
									currentPath={hostProject?.worktreeBaseDir ?? null}
									hostUrl={targetHostUrl}
									hostName={targetHostName}
									isRemoteTarget={isRemoteTarget}
									isHostOnline={isHostOnline}
									isProjectSetup={Boolean(hostProject)}
									onChanged={() => onHostProjectChanged()}
								/>
							</SettingsRow>
							{targetHostUrl && hostProject && (
								<div className="pt-4">
									<div className="mb-3">
										<Label
											htmlFor="project-sparse-checkout"
											className="text-sm font-medium"
										>
											<Trans>Sparse checkout</Trans>
										</Label>
										<p className="mt-0.5 text-xs text-muted-foreground">
											<Trans>
												Folders to check out into new worktrees, one per line,
												relative to the repo root. Files at the root are always
												included. Empty checks out everything.
											</Trans>
										</p>
									</div>
									<SparseCheckoutSection
										// Remount per project AND per target host: the editor
										// holds draft text and pending-save state, and switching
										// either while the field is focused must not carry the
										// draft or an in-flight save across the boundary — a
										// project can be viewed across multiple hosts.
										key={`${projectId}:${targetHostId}`}
										projectId={projectId}
										hostUrl={targetHostUrl}
										// Hosts older than this setting omit the field entirely.
										paths={hostProject.sparseCheckoutPaths ?? []}
										onChanged={() => onHostProjectChanged()}
									/>
								</div>
							)}
						</div>
					) : null}
				</section>

				{targetHostUrl && (
					<SettingsSection
						title={t({ message: "Workspace config" })}
						description={t({
							message:
								"The commands Organon runs to set up, run and archive this project's workspaces, from the repository's config.toml.",
						})}
					>
						{scriptsEditor}
					</SettingsSection>
				)}

				<SettingsSection
					title={t({
						message: "Danger zone",
					})}
				>
					{dangerZone}
				</SettingsSection>
			</div>
		</div>
	);
}
