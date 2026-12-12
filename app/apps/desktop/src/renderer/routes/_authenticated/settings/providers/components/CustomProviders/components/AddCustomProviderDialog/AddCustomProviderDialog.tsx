import { Trans, useLingui } from "@lingui/react/macro";
import { errorMessage } from "@organon/i18n/errors";
import { Button } from "@organon/ui/button";
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from "@organon/ui/dialog";
import { Input } from "@organon/ui/input";
import { Label } from "@organon/ui/label";
import { toast } from "@organon/ui/sonner";
import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { V2_AGENT_CONFIGS_QUERY_KEY } from "renderer/hooks/useV2AgentConfigs";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import {
	type CustomProviderInput,
	type CustomProviderProblem,
	customProviderConfig,
	customProviderProblem,
} from "../../utils/customProviders";

const EMPTY: CustomProviderInput = {
	name: "",
	baseUrl: "",
	key: "",
	model: "",
};

/** OpenBot's custom provider dialog, for Anthropic-compatible endpoints run by Claude Code. */
export function AddCustomProviderDialog({
	hostUrl,
	open,
	onOpenChange,
}: {
	hostUrl: string;
	open: boolean;
	onOpenChange: (open: boolean) => void;
}) {
	const { t } = useLingui();
	const queryClient = useQueryClient();
	const [input, setInput] = useState(EMPTY);
	const [shownProblem, setShownProblem] =
		useState<CustomProviderProblem | null>(null);
	const [saving, setSaving] = useState(false);

	const problemText: Record<CustomProviderProblem, string> = {
		name: t({ message: "Give the provider a name." }),
		url: t({
			message: "Enter the provider's base URL, starting with https://.",
		}),
		"insecure-url": t({
			message: "Use https://. Plain http:// is allowed only for this Mac.",
		}),
		key: t({ message: "Paste the API key as it is, with no spaces." }),
	};

	const close = (next: boolean) => {
		if (saving) return;
		if (!next) {
			setInput(EMPTY);
			setShownProblem(null);
		}
		onOpenChange(next);
	};

	const save = async () => {
		const problem = customProviderProblem(input);
		setShownProblem(problem);
		if (problem) return;
		setSaving(true);
		const client = getHostServiceClientByUrl(hostUrl);
		const account = crypto.randomUUID();
		try {
			await client.providers.saveKey.mutate({
				configId: account,
				key: input.key.trim(),
			});
			try {
				await client.settings.agentConfigs.add.mutate(
					customProviderConfig(input, account),
				);
			} catch (error) {
				await client.providers.deleteKey
					.mutate({ configId: account })
					.catch(() => {});
				throw error;
			}
			await queryClient.invalidateQueries({
				queryKey: V2_AGENT_CONFIGS_QUERY_KEY,
			});
			toast.success(t({ message: `${input.name.trim()} added.` }));
			setSaving(false);
			close(false);
		} catch (error) {
			setSaving(false);
			toast.error(errorMessage(error));
		}
	};

	const field = (
		id: keyof CustomProviderInput,
		label: string,
		props: React.ComponentProps<typeof Input>,
	) => (
		<div className="flex flex-col gap-1.5">
			<Label htmlFor={`custom-provider-${id}`}>{label}</Label>
			<Input
				id={`custom-provider-${id}`}
				value={input[id]}
				onChange={(event) => setInput({ ...input, [id]: event.target.value })}
				{...props}
			/>
		</div>
	);

	return (
		<Dialog open={open} onOpenChange={close}>
			<DialogContent className="max-w-md">
				<DialogHeader>
					<DialogTitle>
						<Trans>Add custom provider</Trans>
					</DialogTitle>
					<DialogDescription>
						<Trans>
							An Anthropic-compatible endpoint, run with Claude Code. The key is
							kept in the macOS Keychain.
						</Trans>
					</DialogDescription>
				</DialogHeader>
				<form
					className="flex flex-col gap-3"
					onSubmit={(event) => {
						event.preventDefault();
						void save();
					}}
				>
					{field("name", t({ message: "Name" }), { placeholder: "OpenRouter" })}
					{field("baseUrl", t({ message: "Base URL" }), {
						placeholder: "https://openrouter.ai/api",
						spellCheck: false,
					})}
					{field("key", t({ message: "API key" }), {
						type: "password",
						autoComplete: "off",
						spellCheck: false,
					})}
					{field("model", t({ message: "Model (optional)" }), {
						spellCheck: false,
					})}
					{shownProblem && (
						<p role="alert" className="text-xs text-destructive">
							{problemText[shownProblem]}
						</p>
					)}
					<DialogFooter>
						<Button type="button" variant="ghost" onClick={() => close(false)}>
							<Trans>Cancel</Trans>
						</Button>
						<Button type="submit" disabled={saving}>
							<Trans>Add provider</Trans>
						</Button>
					</DialogFooter>
				</form>
			</DialogContent>
		</Dialog>
	);
}
