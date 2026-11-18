import { collectResourceMetrics } from "main/lib/resource-metrics";
import { createSystemUsageSampler } from "main/lib/resource-metrics/system-usage";
import { z } from "zod";
import { publicProcedure, router } from "..";
import {
	resourceMetricsSnapshotSchema,
	validateResourceMetricsSnapshot,
} from "./resource-metrics.schema";

const getSnapshotInputSchema = z
	.object({
		mode: z.enum(["interactive", "idle"]).optional(),
		force: z.boolean().optional(),
		organizationId: z.string().optional(),
	})
	.optional();

export const createResourceMetricsRouter = () => {
	const sampleSystemUsage = createSystemUsageSampler();
	return router({
		/** CPU, memory and storage of the whole machine, for the sidebar footer. */
		getSystemUsage: publicProcedure.query(() => sampleSystemUsage()),
		getSnapshot: publicProcedure
			.input(getSnapshotInputSchema)
			.output(resourceMetricsSnapshotSchema)
			.query(async ({ input }) => {
				const snapshot = await collectResourceMetrics({
					mode: input?.mode,
					force: input?.force,
					organizationId: input?.organizationId,
				});
				const validation = validateResourceMetricsSnapshot(snapshot);
				if (!validation.isValid) {
					console.warn(
						"[resource-metrics] Invalid snapshot payload; returning fallback snapshot",
						validation.issues,
					);
				}
				return validation.snapshot;
			}),
	});
};
