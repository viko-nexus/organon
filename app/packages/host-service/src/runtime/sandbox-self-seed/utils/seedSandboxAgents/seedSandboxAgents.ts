import { CLOUD_AGENT_IDS } from "@organon/shared/cloud-agent-launch";
import type { HostDb } from "../../../../db";
import { ensurePresetRow } from "../../../../trpc/router/settings/agent-configs";

export function seedSandboxAgents(db: HostDb): void {
	for (const agent of CLOUD_AGENT_IDS) ensurePresetRow(db, agent);
}
