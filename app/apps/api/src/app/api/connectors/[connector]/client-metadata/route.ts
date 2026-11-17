import { getConnector } from "@organon/shared/connectors";
import { CANONICAL_URLS } from "@organon/shared/constants";
import { withOwnDomainTwins } from "@organon/shared/own-domains";
import { clientMetadataUrl, redirectUriFor } from "@organon/trpc/connectors";

export async function GET(
	_request: Request,
	{ params }: { params: Promise<{ connector: string }> },
) {
	const { connector: slug } = await params;
	if (!getConnector(slug)) {
		return Response.json({ error: "Unknown connector" }, { status: 404 });
	}

	return Response.json(
		{
			client_id: clientMetadataUrl(slug),
			client_name: "Organon",
			client_uri: CANONICAL_URLS.MARKETING,
			redirect_uris: withOwnDomainTwins([redirectUriFor(slug)]),
			grant_types: ["authorization_code", "refresh_token"],
			response_types: ["code"],
			token_endpoint_auth_method: "none",
			application_type: "web",
		},
		{
			headers: {
				"cache-control": "public, max-age=3600",
				"content-type": "application/json",
			},
		},
	);
}
