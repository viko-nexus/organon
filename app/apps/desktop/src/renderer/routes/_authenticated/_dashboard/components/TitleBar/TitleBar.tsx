import { cn } from "@organon/ui/utils";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { ZoomStable } from "renderer/components/ZoomStable";
import { useZoomFactor } from "renderer/hooks/useZoomFactor";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { electronTrpcClient } from "renderer/lib/trpc-client";
import {
	setTitleBarOverlayColor,
	useResolvedTheme,
} from "renderer/stores/theme";
import { useWorkspaceSidebarStore } from "renderer/stores/workspace-sidebar-state";
import { TITLE_BAR_OVERLAY_HEIGHT } from "shared/constants";
import { toHex } from "shared/themes/utils";
import {
	useTitleBarSideBox,
	useTitleBarSlots,
} from "../../providers/TitleBarSlotsProvider";
import { AppMenuButton } from "../AppMenuButton";
import { NavigationControls } from "../NavigationControls";
import { NAVIGATION_RAIL_WIDTH } from "../NavigationRail";
import { OfflineBadge } from "../OfflineBadge";
import { PortsDropdown } from "../PortsDropdown";
import { SidebarToggle } from "../SidebarToggle";
import {
	WINDOW_CONTROLS_INSET_WIDTH,
	WindowControlsInset,
} from "../WindowControlsInset";
import { NewWorkspaceButton } from "./components/NewWorkspaceButton";
import { WorkspaceSwitcherButton } from "./components/WorkspaceSwitcherButton";
import { shellFrameColor } from "./utils/shellFrameColor";
import { sideSlotFlex } from "./utils/sideSlotFlex";

/** macOS draws the window buttons in the first 80 physical pixels, whatever the page zoom. */
const TRAFFIC_LIGHTS_WIDTH = 80;
const ROW_HEIGHT = 44;

/**
 * The window's top row: window controls and history, then the open screen's
 * tab bar, with the right pane's tab bar above the right pane.
 *
 * On macOS the row keeps a constant physical height under page zoom, so its
 * controls stay in line with the fixed window buttons; the tab slots
 * counter-zoom their content to match.
 */
export function TitleBar() {
	const { setMain, setSide, mainClaims } = useTitleBarSlots();
	const sideBox = useTitleBarSideBox();
	const leadingRef = useRef<HTMLDivElement>(null);
	const [leadingRight, setLeadingRight] = useState(0);
	useLayoutEffect(() => {
		const leading = leadingRef.current;
		if (!leading) return;
		const measure = () =>
			setLeadingRight(leading.getBoundingClientRect().right);
		measure();
		const observer = new ResizeObserver(measure);
		observer.observe(leading);
		window.addEventListener("resize", measure);
		return () => {
			observer.disconnect();
			window.removeEventListener("resize", measure);
		};
	}, []);
	const { data: platform } = electronTrpc.window.getPlatform.useQuery();
	const isMac = platform === undefined || platform === "darwin";
	const zoomFactor = useZoomFactor();
	const isListPanelCollapsed = useWorkspaceSidebarStore((state) =>
		state.isCollapsed(),
	);
	const theme = useResolvedTheme();

	// The Windows/Linux window controls are painted by the window, so they take
	// this row's colour and height only while the row is on screen.
	const { background, foreground } = theme.ui;
	useEffect(() => {
		const setOverlay = (color: string, symbolColor: string, height: number) =>
			electronTrpcClient.window.setTitleBarOverlay
				.mutate({
					color: toHex(color),
					symbolColor: toHex(symbolColor),
					height,
				})
				.catch((error: unknown) => {
					console.warn("[TitleBar] window controls overlay not updated", error);
				});
		setTitleBarOverlayColor((ui) =>
			shellFrameColor(ui.background, ui.foreground),
		);
		setOverlay(shellFrameColor(background, foreground), foreground, ROW_HEIGHT);
		return () => {
			setTitleBarOverlayColor(null);
			setOverlay(background, foreground, TITLE_BAR_OVERLAY_HEIGHT);
		};
	}, [background, foreground]);
	const slotStyle = isMac
		? {
				zoom: 1 / zoomFactor,
				width: `${zoomFactor * 100}%`,
				height: `${zoomFactor * 100}%`,
			}
		: undefined;

	// Keyed, so switching sides moves the slot instead of remounting it.
	const sideSlot = (
		<div
			key="side-slot"
			className={cn(
				"relative min-w-0 overflow-hidden",
				sideBox === null && "hidden",
			)}
			style={
				sideBox === null
					? undefined
					: {
							flex: sideSlotFlex(
								sideBox,
								leadingRight,
								WINDOW_CONTROLS_INSET_WIDTH,
							),
						}
			}
		>
			<div
				ref={setSide}
				className="absolute top-0 left-0 flex size-full"
				style={slotStyle}
			/>
		</div>
	);

	return (
		<div
			className="flex h-11 shrink-0 items-stretch [--header-tab-selected:var(--shell-tab-selected)]"
			style={isMac ? { height: `${ROW_HEIGHT / zoomFactor}px` } : undefined}
		>
			{isMac ? (
				<div
					className="drag h-full shrink-0"
					style={{ width: TRAFFIC_LIGHTS_WIDTH / zoomFactor }}
				/>
			) : (
				<>
					<div
						className="drag h-full shrink-0"
						style={{ width: "env(titlebar-area-x, 0px)" }}
					/>
					<div
						className="flex shrink-0 items-center justify-center"
						style={{ width: NAVIGATION_RAIL_WIDTH }}
					>
						<AppMenuButton />
					</div>
				</>
			)}
			<div ref={leadingRef} className="flex shrink-0 items-center pr-1">
				<ZoomStable enabled={isMac} className="flex items-center gap-0.5">
					<NavigationControls />
					<SidebarToggle />
					{isListPanelCollapsed && <WorkspaceSwitcherButton />}
					{isListPanelCollapsed && <NewWorkspaceButton />}
					<PortsDropdown align="start" />
					<OfflineBadge />
				</ZoomStable>
			</div>
			{sideBox?.edge === "left" && sideSlot}
			<div
				className={cn(
					"relative min-w-0 flex-1 overflow-hidden",
					mainClaims === 0 && "hidden",
				)}
			>
				<div
					ref={setMain}
					className="absolute top-0 left-0 flex size-full"
					style={slotStyle}
				/>
			</div>
			{mainClaims === 0 && <div className="drag h-full min-w-0 flex-1" />}
			{sideBox?.edge !== "left" && sideSlot}
			<WindowControlsInset inTitleBar />
		</div>
	);
}
