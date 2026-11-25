import { Trans, useLingui } from "@lingui/react/macro";
import { LuChevronsDownUp, LuChevronsUpDown } from "react-icons/lu";
import { ToolbarMenuButton } from "renderer/routes/_authenticated/_dashboard/components/ToolbarMenuButton";
import {
	areAllSectionsCollapsed,
	isPersistedSectionKey,
	useV2WorkspacesCollapseStore,
} from "renderer/routes/_authenticated/_dashboard/v2-workspaces/stores/v2WorkspacesCollapseStore";
import { useV2ProjectLocalMetaStore } from "renderer/stores/v2-project-local-meta";

/** Opens or closes every group of the Workspaces list at once. */
export function V2WorkspacesCollapseAllButton() {
	const { t } = useLingui();
	const sectionKeys = useV2WorkspacesCollapseStore(
		(state) => state.sectionKeys,
	);
	const sessionCollapsed = useV2WorkspacesCollapseStore(
		(state) => state.sessionCollapsed,
	);
	const setSessionCollapsed = useV2WorkspacesCollapseStore(
		(state) => state.setSessionCollapsed,
	);
	const persisted = useV2ProjectLocalMetaStore((state) => state.projects);
	const setPersistedCollapsed = useV2ProjectLocalMetaStore(
		(state) => state.setProjectCollapsed,
	);

	// A flat list has no groups to open or close.
	if (sectionKeys.length === 0) return null;

	const allCollapsed = areAllSectionsCollapsed(sectionKeys, (key) =>
		isPersistedSectionKey(key)
			? (persisted[key]?.isCollapsed ?? false)
			: sessionCollapsed.has(key),
	);
	const toggleAll = () => {
		const collapse = !allCollapsed;
		setSessionCollapsed(
			sectionKeys.filter((key) => !isPersistedSectionKey(key)),
			collapse,
		);
		for (const key of sectionKeys.filter(isPersistedSectionKey)) {
			setPersistedCollapsed(key, collapse);
		}
	};
	const label = allCollapsed
		? t({ message: "Expand all" })
		: t({ message: "Collapse all" });

	return (
		<ToolbarMenuButton aria-label={label} title={label} onClick={toggleAll}>
			{allCollapsed ? (
				<LuChevronsUpDown className="size-3.5" />
			) : (
				<LuChevronsDownUp className="size-3.5" />
			)}
			<span className="@max-2xl:hidden">
				{allCollapsed ? <Trans>Expand all</Trans> : <Trans>Collapse all</Trans>}
			</span>
		</ToolbarMenuButton>
	);
}
