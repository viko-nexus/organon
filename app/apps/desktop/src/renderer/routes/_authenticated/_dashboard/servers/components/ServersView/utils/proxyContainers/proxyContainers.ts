import type { ServerContainer } from "shared/servers";

const PROXY_IMAGES = new Set([
	"traefik",
	"nginx",
	"openresty",
	"caddy",
	"haproxy",
	"envoy",
	"nginx-proxy-manager",
]);

/** The image's own name: no registry, owner, tag or digest. */
function imageName(image: string): string {
	return (image.split("/").at(-1) ?? image).split(/[:@]/)[0] ?? image;
}

/** Containers that run a reverse proxy or web server, by their image. */
export function proxyContainers(items: ServerContainer[]): ServerContainer[] {
	return items.filter((item) => PROXY_IMAGES.has(imageName(item.image)));
}
