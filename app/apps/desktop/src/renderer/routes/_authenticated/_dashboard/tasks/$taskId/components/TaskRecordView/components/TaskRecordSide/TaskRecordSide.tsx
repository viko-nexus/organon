import { Trans } from "@lingui/react/macro";
import { SiLinear } from "react-icons/si";
import { CloudSection } from "renderer/routes/_authenticated/_dashboard/components/CloudSection";
import { ProjectPicker } from "renderer/routes/_authenticated/_dashboard/components/ProjectPicker";
import { PropertyRow } from "renderer/routes/_authenticated/_dashboard/components/PropertyRow";
import {
	type RecordLabel,
	RecordLabels,
} from "renderer/routes/_authenticated/_dashboard/components/RecordLabels";
import type { TaskProjectValue, TaskRecord } from "../../../../types";
import { AssigneeProperty } from "./components/AssigneeProperty";
import { PriorityProperty } from "./components/PriorityProperty";
import { StatusProperty } from "./components/StatusProperty";

interface TaskRecordSideProps {
	task: TaskRecord;
	importSource: { externalUrl: string } | null;
	project: TaskProjectValue | null;
	projects: TaskProjectValue[];
	labels: RecordLabel[];
	knownLabels: RecordLabel[];
	onAddLabel: (name: string) => void;
	onRemoveLabel: (labelId: string) => void;
	onSetProject: (projectId: string | null) => void;
	onCreateProject: (name: string) => void;
}

export function TaskRecordSide({
	task,
	importSource,
	project,
	projects,
	labels,
	knownLabels,
	onAddLabel,
	onRemoveLabel,
	onSetProject,
	onCreateProject,
}: TaskRecordSideProps) {
	return (
		<aside className="space-y-4 px-3 py-[18px] text-[13px]">
			<CloudSection title={<Trans>Properties</Trans>}>
				<PropertyRow label={<Trans>Status</Trans>}>
					<StatusProperty task={task} />
				</PropertyRow>
				<PropertyRow label={<Trans>Priority</Trans>}>
					<PriorityProperty task={task} />
				</PropertyRow>
				<PropertyRow label={<Trans>Assignee</Trans>}>
					<AssigneeProperty task={task} />
				</PropertyRow>
				<PropertyRow label={<Trans>Project</Trans>}>
					<ProjectPicker
						project={project}
						projects={projects}
						onSetProject={onSetProject}
						onCreateProject={onCreateProject}
					/>
				</PropertyRow>
				{importSource && (
					<a
						href={importSource.externalUrl}
						target="_blank"
						rel="noopener noreferrer"
						className="flex items-center gap-2 text-muted-foreground hover:text-foreground"
					>
						<SiLinear className="size-3.5" />
						<Trans>Imported from Linear</Trans>
					</a>
				)}
			</CloudSection>
			<CloudSection title={<Trans>Labels</Trans>}>
				<div className="px-2 py-1">
					<RecordLabels
						labels={labels}
						knownLabels={knownLabels}
						onAddLabel={onAddLabel}
						onRemoveLabel={onRemoveLabel}
					/>
				</div>
			</CloudSection>
		</aside>
	);
}
