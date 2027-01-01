import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { localGithub } from "renderer/lib/github/localGithub";

const github = localGithub();

/** GitHub's signed attachment URLs stop working after five minutes. */
const SIGNED_URL_FRESH_MS = 4 * 60_000;

interface GithubAttachmentImageProps {
	url: string;
	renderImage: (src: string, onError: () => void) => ReactNode;
	fallback: ReactNode;
}

/** A private repository's attachment, loaded through the GitHub login on this machine. */
export function GithubAttachmentImage({
	url,
	renderImage,
	fallback,
}: GithubAttachmentImageProps) {
	const signed = useQuery({
		queryKey: ["github-attachment-url", url],
		queryFn: () => github.getAttachmentUrl.query({ url }),
		staleTime: (query) => (query.state.data?.url ? SIGNED_URL_FRESH_MS : 0),
		gcTime: SIGNED_URL_FRESH_MS,
		retry: false,
		refetchOnWindowFocus: false,
	});
	const [failedUrl, setFailedUrl] = useState<string | null>(null);
	if (signed.isPending) return null;
	const signedUrl = signed.data?.url;
	if (!signedUrl || signedUrl === failedUrl) return fallback;
	return renderImage(signedUrl, () => setFailedUrl(signedUrl));
}
