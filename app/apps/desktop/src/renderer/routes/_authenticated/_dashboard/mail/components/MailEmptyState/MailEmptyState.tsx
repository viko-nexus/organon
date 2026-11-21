import { Trans } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { LuMail } from "react-icons/lu";

export function MailEmptyState({ onAdd }: { onAdd: () => void }) {
	return (
		<div className="flex flex-1 items-center justify-center p-8">
			<div className="flex max-w-md flex-col items-center gap-3 text-center">
				<LuMail className="size-8 text-muted-foreground" strokeWidth={1.5} />
				<h2 className="text-base font-medium">
					<Trans>Your email, next to your work</Trans>
				</h2>
				<p className="text-sm text-muted-foreground text-wrap-pretty">
					<Trans>
						Add Gmail, Yahoo or email on your own domain. Organon checks for new
						mail in the background without keeping a web page open.
					</Trans>
				</p>
				<Button className="mt-2" onClick={onAdd}>
					<Trans>Add an email account</Trans>
				</Button>
			</div>
		</div>
	);
}
