import { type UseQueryOptions, useQuery } from "@tanstack/react-query";
import {
	getHostServiceClientByUrl,
	getLocalHostServiceClient,
	type HostServiceClient,
} from "renderer/lib/host-service-client";
import { hostQueryFn } from "renderer/lib/hostQueryFn";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";

const detect = {
	detectGit: (client: HostServiceClient) => client.system.detectGit.query(),
	detectGhCli: (client: HostServiceClient) => client.system.detectGhCli.query(),
	detectBrew: (client: HostServiceClient) => client.system.detectBrew.query(),
};

type Tool = keyof typeof detect;
type Detected<T extends Tool> = Awaited<ReturnType<(typeof detect)[T]>>;

export function systemDetectQueryKey(tool: Tool) {
	return ["local-host-system", tool] as const;
}

/** A tool on this machine, as the local host finds it on the login shell's `PATH`. */
export function useSystemDetect<T extends Tool>(
	tool: T,
	options: Omit<
		UseQueryOptions<Detected<T>>,
		"queryKey" | "queryFn" | "enabled"
	> = {},
) {
	const { activeHostUrl } = useLocalHostService();
	return useQuery({
		...options,
		queryKey: systemDetectQueryKey(tool),
		queryFn: hostQueryFn(
			activeHostUrl,
			(hostUrl) =>
				detect[tool](getHostServiceClientByUrl(hostUrl)) as Promise<
					Detected<T>
				>,
		),
		enabled: activeHostUrl !== null,
	});
}

export async function detectOnLocalHost<T extends Tool>(
	tool: T,
): Promise<Detected<T>> {
	const client = getLocalHostServiceClient();
	if (!client) throw new Error("This machine's host is not running");
	return detect[tool](client) as Promise<Detected<T>>;
}
