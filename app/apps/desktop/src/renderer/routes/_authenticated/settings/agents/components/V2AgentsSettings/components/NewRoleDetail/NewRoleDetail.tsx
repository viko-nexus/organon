import { Trans, useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { Input } from "@organon/ui/input";
import { useState } from "react";
import { AgentDetailHeader, Section } from "../AgentFormControls";

interface NewRoleDetailProps {
	onCreate: (label: string) => void;
	onCancel: () => void;
	isSubmitting: boolean;
}

/** Names a new agent; it then runs on every provider that supports agents. */
export function NewRoleDetail({
	onCreate,
	onCancel,
	isSubmitting,
}: NewRoleDetailProps) {
	const { t } = useLingui();
	const [label, setLabel] = useState("");
	const canCreate = label.trim().length > 0 && !isSubmitting;

	return (
		<div className="p-6 max-w-3xl w-full mx-auto">
			<AgentDetailHeader
				presetId="custom"
				title={t({ message: "New agent" })}
				subtitle={t({
					message:
						"Name it, then write its persona and pick its skills on its page.",
				})}
			/>
			<form
				className="space-y-6"
				onSubmit={(e) => {
					e.preventDefault();
					if (canCreate) onCreate(label.trim());
				}}
			>
				<Section title={t({ message: "Label" })}>
					<Input
						id="new-agent-label"
						autoFocus
						placeholder={t({ message: "Code Reviewer" })}
						value={label}
						onChange={(e) => setLabel(e.target.value)}
					/>
				</Section>
				<div className="flex justify-end gap-2">
					<Button type="button" variant="ghost" size="sm" onClick={onCancel}>
						<Trans>Cancel</Trans>
					</Button>
					<Button type="submit" size="sm" disabled={!canCreate}>
						<Trans>Create agent</Trans>
					</Button>
				</div>
			</form>
		</div>
	);
}
