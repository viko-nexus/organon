import { Trans } from "@lingui/react/macro";
import type { RendererContext } from "@organon/panes";
import {
	ResizableHandle,
	ResizablePanel,
	ResizablePanelGroup,
} from "@organon/ui/resizable";
import { cn } from "@organon/ui/utils";
import {
	type ReactNode,
	useEffect,
	useLayoutEffect,
	useRef,
	useState,
} from "react";
import type { ImperativePanelHandle } from "react-resizable-panels";
import { useFileTreeVisibilityStore } from "../../../../state/fileTreeVisibilityStore";
import type { FilePaneData, PaneViewerData } from "../../../../types";
import { openFileFromTree } from "../../../../utils/openFileFromTree";
import { useElementWidth } from "../../hooks/useElementWidth";
import { FileBreadcrumb } from "./components/FileBreadcrumb";
import { FileViewFloatingActions } from "./components/FileViewFloatingActions";
import { FileViewTree } from "./components/FileViewTree";
import {
	TREE_DEFAULT_WIDTH,
	TREE_MAX_SIZE,
	treeMinSizeForWidth,
	treeSizeForWidth,
	treeWidthForSize,
} from "./utils/treePanelSize";

const TREE_TOGGLE_MS = 200;
const SIDE_BY_SIDE_MIN_WIDTH = 420;
const NARROW_LAYOUTS: Record<"tree" | "split" | "file", number[]> = {
	tree: [100, 0],
	split: [50, 50],
	file: [0, 100],
};

interface FileViewLayoutProps {
	context: RendererContext<PaneViewerData>;
	workspaceId: string;
	showTree: boolean;
	onSearch?: () => void;
	children?: ReactNode;
}

export function FileViewLayout({
	context,
	workspaceId,
	showTree,
	onSearch,
	children,
}: FileViewLayoutProps) {
	const filePath =
		context.pane.kind === "file"
			? (context.pane.data as FilePaneData).filePath
			: undefined;
	const storedVisible = useFileTreeVisibilityStore((state) => state.visible);
	const setVisible = useFileTreeVisibilityStore((state) => state.setVisible);
	const narrowVisible = useFileTreeVisibilityStore(
		(state) => state.narrowVisible,
	);
	const setNarrowVisible = useFileTreeVisibilityStore(
		(state) => state.setNarrowVisible,
	);
	const toggleNarrow = useFileTreeVisibilityStore(
		(state) => state.toggleNarrow,
	);
	const visible = filePath ? storedVisible : true;
	const groupRef = useRef<React.ComponentRef<typeof ResizablePanelGroup>>(null);
	const treePanelRef = useRef<ImperativePanelHandle>(null);
	const [animating, setAnimating] = useState(false);
	const [rootElement, setRootElement] = useState<HTMLDivElement | null>(null);
	const width = useElementWidth(rootElement);
	const isNarrow = width !== null && width < SIDE_BY_SIDE_MIN_WIDTH;
	// The tree keeps its pixel width when the pane resizes; a drag sets it.
	const treeWidthRef = useRef(TREE_DEFAULT_WIDTH);
	const draggingRef = useRef(false);
	const treeSize = treeSizeForWidth(width, treeWidthRef.current);
	const treeSizeRef = useRef(treeSize);
	treeSizeRef.current = treeSize;
	const narrowLayout = !isNarrow
		? null
		: !filePath
			? "tree"
			: narrowVisible
				? "split"
				: "file";
	const isNarrowRef = useRef(isNarrow);
	isNarrowRef.current = isNarrow;
	const visibleRef = useRef(visible);
	visibleRef.current = visible;

	useLayoutEffect(() => {
		const group = groupRef.current;
		if (!group) return;
		if (narrowLayout) {
			group.setLayout(NARROW_LAYOUTS[narrowLayout]);
		} else {
			group.setLayout(
				visibleRef.current ? [treeSize, 100 - treeSize] : [0, 100],
			);
		}
	}, [narrowLayout, treeSize]);

	useEffect(() => {
		const panel = treePanelRef.current;
		if (isNarrowRef.current || !panel || panel.isExpanded() === visible) return;
		setAnimating(true);
		if (visible) {
			panel.expand();
			if (panel.getSize() < treeSizeRef.current) {
				panel.resize(treeSizeRef.current);
			}
		} else {
			panel.collapse();
		}
		const timer = setTimeout(() => setAnimating(false), TREE_TOGGLE_MS);
		return () => clearTimeout(timer);
	}, [visible]);

	const tabHasTreePane =
		context.pane.kind !== "files" &&
		Object.values(context.tab.panes).some((pane) => pane.kind === "files");
	if (!showTree || tabHasTreePane) return children;

	const panelTransition =
		animating && !isNarrow && "transition-[flex-grow] duration-200 ease-out";
	const treeFillsPane = isNarrow && !filePath;
	return (
		<div
			ref={setRootElement}
			data-file-view
			className="relative h-full w-full min-w-0"
		>
			<ResizablePanelGroup ref={groupRef} direction="horizontal">
				<ResizablePanel
					id="file-view-tree"
					order={1}
					ref={treePanelRef}
					defaultSize={visible ? treeSize : 0}
					minSize={isNarrow ? 20 : treeMinSizeForWidth(width)}
					maxSize={isNarrow ? 100 : TREE_MAX_SIZE}
					onResize={(size) => {
						if (draggingRef.current && width && !isNarrow && size > 0) {
							treeWidthRef.current = treeWidthForSize(width, size);
						}
					}}
					collapsible={Boolean(filePath) || isNarrow}
					collapsedSize={0}
					onCollapse={() => {
						if (!isNarrowRef.current) setVisible(false);
						else if (filePath) setNarrowVisible(false);
					}}
					onExpand={() => {
						if (!isNarrowRef.current) setVisible(true);
						else if (filePath) setNarrowVisible(true);
					}}
					className={cn(panelTransition)}
				>
					<div className="flex h-full min-w-0 flex-col">
						<div
							className={cn(
								"min-h-0 flex-1 overflow-hidden",
								!treeFillsPane && "border-r border-border/60",
							)}
						>
							<FileViewTree
								context={context}
								workspaceId={workspaceId}
								onSearch={onSearch}
							/>
						</div>
					</div>
				</ResizablePanel>
				<ResizableHandle
					className={cn(
						"bg-transparent",
						(isNarrow ? narrowLayout !== "split" : !visible) &&
							"pointer-events-none",
					)}
					onDragging={(dragging) => {
						draggingRef.current = dragging;
					}}
					onDoubleClick={() => {
						treeWidthRef.current = TREE_DEFAULT_WIDTH;
						const size = treeSizeForWidth(width, TREE_DEFAULT_WIDTH);
						groupRef.current?.setLayout([size, 100 - size]);
					}}
				/>
				<ResizablePanel
					id="file-view-content"
					order={2}
					minSize={isNarrow ? 0 : 30}
					collapsible={isNarrow}
					collapsedSize={0}
					className={cn(panelTransition)}
				>
					<div className="relative h-full min-w-0">
						{children ?? (
							<div className="flex h-full items-center justify-center p-4 text-center text-sm text-muted-foreground/60">
								<Trans>Select a file to view it here</Trans>
							</div>
						)}
						{filePath && (
							<FileBreadcrumb
								key={filePath}
								workspaceId={workspaceId}
								filePath={filePath}
								onOpenFile={(path) =>
									openFileFromTree({
										store: context.store,
										filePath: path,
										workspaceId,
										sourcePaneId: context.pane.id,
									})
								}
							/>
						)}
					</div>
				</ResizablePanel>
			</ResizablePanelGroup>
			{filePath && (
				<FileViewFloatingActions
					workspaceId={workspaceId}
					filePath={filePath}
					treeToggle={
						isNarrow
							? { visible: narrowVisible, onToggle: toggleNarrow }
							: undefined
					}
				/>
			)}
		</div>
	);
}
