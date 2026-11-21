import { createFileRoute } from "@tanstack/react-router";
import { MailView } from "./components/MailView";

export type MailSearch = { account?: string; folder?: string };

export const Route = createFileRoute("/_authenticated/_dashboard/mail/")({
	component: MailPage,
	validateSearch: (search: Record<string, unknown>): MailSearch => ({
		account: typeof search.account === "string" ? search.account : undefined,
		folder: typeof search.folder === "string" ? search.folder : undefined,
	}),
});

function MailPage() {
	const { account, folder } = Route.useSearch();
	return <MailView accountId={account ?? null} folder={folder ?? "INBOX"} />;
}
