import { describe, expect, test } from "bun:test";
import type { ServerContainer } from "shared/servers";
import { proxyContainers } from "./proxyContainers";

const item = (name: string, image: string): ServerContainer => ({
	name,
	image,
	state: "running",
	health: null,
	exitCode: null,
	status: "Up 1 day",
	restartedRecently: false,
	restartCount: null,
	startedAt: null,
});

describe("proxyContainers", () => {
	test("finds reverse proxies by their image, with or without a registry and tag", () => {
		expect(
			proxyContainers([
				item("traefik", "traefik:v3.1"),
				item("edge", "docker.io/library/nginx:1.27-alpine"),
				item("npm", "jc21/nginx-proxy-manager:latest"),
				item("caddy", "caddy"),
				item("api", "acme/api:1.2"),
				item("exporter", "nginx/nginx-prometheus-exporter:1.1"),
				item("redis", "redis:7"),
			]).map((c) => c.name),
		).toEqual(["traefik", "edge", "npm", "caddy"]);
	});
});
