import { ORGANIZATION_HEADER } from "@organon/shared/constants";

export function pluginMcpHeaders(
	bearer: string,
	organizationId: string | undefined,
): Record<string, string> {
	const headers: Record<string, string> = {};
	if (bearer) headers.Authorization = `Bearer ${bearer}`;
	if (organizationId) headers[ORGANIZATION_HEADER] = organizationId;
	return headers;
}
