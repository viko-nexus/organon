import { expect, test } from "bun:test";
import { createTestHost } from "../helpers/createTestHost";
import { seedProject } from "../helpers/seed";

test("the bridge broadcasts on the host's own event bus, behind the host secret", async () => {
	const host = await createTestHost();
	try {
		const { id: projectId } = seedProject(host, { repoPath: "/tmp/bridge-repo" });
		const seen: unknown[] = [];
		const original = host.eventBus.broadcastProjectChanged.bind(host.eventBus);
		host.eventBus.broadcastProjectChanged = (event) => {
			seen.push(event);
			original(event);
		};
		const post = (authorization?: string) =>
			host.fetch("http://host/front-door/bridge", {
				method: "POST",
				headers: {
					"content-type": "application/json",
					...(authorization ? { authorization } : {}),
				},
				body: JSON.stringify({
					messages: [{ kind: "project", projectId, change: "updated" }],
				}),
			});

		expect((await post()).status).toBe(401);
		expect(seen).toHaveLength(0);

		const response = await post(`Bearer ${host.psk}`);
		expect(response.status).toBe(200);
		expect(await response.json()).toEqual({ applied: 1, missing: [] });
		expect(seen).toMatchObject([
			{ projectId, eventType: "updated", project: { id: projectId } },
		]);
	} finally {
		await host.dispose();
	}
});
