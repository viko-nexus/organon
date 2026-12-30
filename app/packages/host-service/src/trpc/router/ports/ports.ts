import type { DetectedPort } from "@organon/port-scanner";
import { z } from "zod";
import { portManager } from "../../../ports/port-manager";
import { getLabelsForWorkspace } from "../../../ports/static-ports";
import { protectedProcedure, router } from "../../index";

export interface EnrichedPort extends DetectedPort {
	label: string | null;
}

const getAllInputSchema = z.object({
	workspaceIds: z.array(z.string()).min(1),
});

export const portsRouter = router({
	getAll: protectedProcedure
		.input(getAllInputSchema)
		.query(({ ctx, input }): EnrichedPort[] => {
			const requestedWorkspaceIds = new Set(input.workspaceIds);
			const resolve = (workspaceId: string): string | null => {
				try {
					return ctx.runtime.filesystem.resolveWorkspaceRoot(workspaceId);
				} catch {
					// Workspace deleted or unknown — no labels for this row.
					return null;
				}
			};
			const labelsByWorkspace = new Map<
				string,
				ReturnType<typeof getLabelsForWorkspace>
			>();
			return portManager
				.getAllPorts()
				.filter((port) => requestedWorkspaceIds.has(port.workspaceId))
				.map((port) => {
					let labels = labelsByWorkspace.get(port.workspaceId);
					if (!labelsByWorkspace.has(port.workspaceId)) {
						labels = getLabelsForWorkspace(resolve, port.workspaceId);
						labelsByWorkspace.set(port.workspaceId, labels);
					}
					return { ...port, label: labels?.get(port.port) ?? null };
				});
		}),

	kill: protectedProcedure
		.input(
			z.object({
				workspaceId: z.string(),
				terminalId: z.string(),
				port: z.number().int().positive(),
			}),
		)
		.mutation(
			async ({ input }): Promise<{ success: boolean; error?: string }> => {
				return portManager.killPort(input);
			},
		),
});
