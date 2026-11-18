import { Trans, useLingui } from "@lingui/react/macro";
import type { RemoteAccessProvider } from "@organon/local-db";
import { Button } from "@organon/ui/button";
import { RadioGroup, RadioGroupItem } from "@organon/ui/radio-group";
import { cn } from "@organon/ui/utils";
import { LuCheck, LuCopy } from "react-icons/lu";
import { useCopyToClipboard } from "renderer/hooks/useCopyToClipboard";
import { electronTrpc } from "renderer/lib/electron-trpc";
import { useRemoteAccessStatus } from "../../hooks/useRemoteAccessStatus";

const PROVIDER_NAMES: Record<RemoteAccessProvider, string> = {
	"cloudflare-mesh": "Cloudflare Mesh",
	tailscale: "Tailscale",
};

/** The app that connects this Mac to each network. */
const PROVIDER_APPS: Record<RemoteAccessProvider, string> = {
	"cloudflare-mesh": "Cloudflare One Client",
	tailscale: "Tailscale",
};

export function RemoteAccessNetwork() {
	const { t } = useLingui();
	const utils = electronTrpc.useUtils();
	const { data: status } = useRemoteAccessStatus();
	const { copyToClipboard, copied } = useCopyToClipboard();
	const setProvider = electronTrpc.remoteAccess.setProvider.useMutation({
		onSettled: () => utils.remoteAccess.getStatus.invalidate(),
	});

	const hints: Record<RemoteAccessProvider, string> = {
		"cloudflare-mesh": t({
			message:
				"Free for up to 50 users. Install the Cloudflare One Client on both computers and enroll them in your Zero Trust organization.",
		}),
		tailscale: t({
			message:
				"Install Tailscale on both computers and sign in to the same tailnet. Its free plan is for personal, non-commercial use.",
		}),
	};

	const provider = status?.provider ?? "cloudflare-mesh";
	const appName = PROVIDER_APPS[provider];
	const range = status?.range ?? "";
	const address = status?.address ?? null;

	return (
		<section className="space-y-3">
			<h3 className="font-medium">
				<Trans>Private network</Trans>
			</h3>
			<RadioGroup
				value={provider}
				onValueChange={(value) =>
					setProvider.mutate({ provider: value as RemoteAccessProvider })
				}
				disabled={!status || setProvider.isPending}
				className="gap-2"
			>
				{(Object.keys(PROVIDER_NAMES) as RemoteAccessProvider[]).map(
					(value) => (
						<label
							key={value}
							htmlFor={`remote-access-${value}`}
							className={cn(
								"flex cursor-pointer items-start gap-3 rounded-md border px-3 py-2.5",
								value === provider ? "border-foreground/30" : "border-border",
							)}
						>
							<RadioGroupItem
								id={`remote-access-${value}`}
								value={value}
								className="mt-0.5"
							/>
							<span className="space-y-0.5">
								<span className="block text-sm font-medium">
									{PROVIDER_NAMES[value]}
								</span>
								<span className="block text-xs text-muted-foreground">
									{hints[value]}
								</span>
							</span>
						</label>
					),
				)}
			</RadioGroup>
			{status && (
				<div className="flex flex-wrap items-center gap-3 text-sm">
					<span
						aria-hidden="true"
						className={cn(
							"size-2 shrink-0 rounded-full",
							address ? "bg-emerald-500" : "bg-muted-foreground/40",
						)}
					/>
					{address ? (
						<>
							<span>
								<Trans>
									Connected. This Mac is at{" "}
									<span className="font-mono select-text">{address}</span>.
								</Trans>
							</span>
							<Button
								variant="outline"
								size="sm"
								className="h-7 gap-1.5 text-xs"
								onClick={() => void copyToClipboard(`vnc://${address}`)}
							>
								{copied ? (
									<LuCheck className="size-3.5" />
								) : (
									<LuCopy className="size-3.5" />
								)}
								<Trans>Copy Screen Sharing address</Trans>
							</Button>
						</>
					) : (
						<span className="text-muted-foreground">
							<Trans>
								Not connected: this Mac has no address in{" "}
								<span className="font-mono">{range}</span>. Open {appName} and
								connect.
							</Trans>
						</span>
					)}
				</div>
			)}
		</section>
	);
}
