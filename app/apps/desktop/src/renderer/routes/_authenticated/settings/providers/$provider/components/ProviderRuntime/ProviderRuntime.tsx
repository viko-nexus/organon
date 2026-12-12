import { Trans } from "@lingui/react/macro";
import type { AppRouter } from "@organon/host-service";
import { getAgentModelSupport } from "@organon/shared/agent-models";
import { useQuery } from "@tanstack/react-query";
import type { inferRouterInputs } from "@trpc/server";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";

type DiagnosedProvider =
	inferRouterInputs<AppRouter>["providers"]["diagnostics"]["provider"];

/** OpenBot's Runtime and Diagnostics card, then its Models card, for one CLI provider. */
export function ProviderRuntime({
	hostUrl,
	provider,
}: {
	hostUrl: string | null;
	provider: DiagnosedProvider;
}) {
	const diagnostics = useQuery({
		queryKey: ["provider-diagnostics", hostUrl, provider],
		enabled: !!hostUrl,
		queryFn: () => {
			if (!hostUrl) throw new Error("No host connection.");
			return getHostServiceClientByUrl(hostUrl).providers.diagnostics.query({
				provider,
			});
		},
		staleTime: 60_000,
		// A refusal means the Rust host is off: retrying will not change that.
		retry: false,
	});
	const models = getAgentModelSupport(provider)?.models ?? [];
	const cli = diagnostics.data;

	return (
		<div className="mx-auto grid w-full max-w-5xl gap-3 px-6 pt-4 md:grid-cols-2">
			<section className="flex flex-col gap-1.5 rounded-lg border px-3 py-2 text-xs">
				<h3 className="font-medium">
					<Trans>Runtime</Trans>
				</h3>
				{!hostUrl ? (
					<span className="text-muted-foreground">
						<Trans>No host connection.</Trans>
					</span>
				) : diagnostics.isPending ? (
					<span className="text-muted-foreground">
						<Trans>Checking…</Trans>
					</span>
				) : diagnostics.isError || !cli ? (
					<span className="text-muted-foreground">
						<Trans>Could not check this CLI.</Trans>
					</span>
				) : (
					<dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1">
						<dt className="text-muted-foreground">
							<Trans>Status</Trans>
						</dt>
						<dd
							className={cli.supported ? "text-emerald-600" : "text-amber-600"}
						>
							{!cli.path ? (
								<Trans>Not installed</Trans>
							) : !cli.version ? (
								<Trans>Version unknown</Trans>
							) : cli.supported ? (
								<Trans>Ready</Trans>
							) : (
								<Trans>Needs {cli.minVersion} or newer</Trans>
							)}
						</dd>
						<dt className="text-muted-foreground">
							<Trans>Command</Trans>
						</dt>
						<dd className="truncate font-mono" title={cli.path ?? undefined}>
							{cli.path ?? cli.binary}
						</dd>
						<dt className="text-muted-foreground">
							<Trans>Version</Trans>
						</dt>
						<dd className="font-mono">{cli.version ?? "—"}</dd>
						{!cli.supported && cli.upgrade && (
							<>
								<dt className="text-muted-foreground">
									<Trans>Fix</Trans>
								</dt>
								<dd className="select-all font-mono">{cli.upgrade}</dd>
							</>
						)}
					</dl>
				)}
			</section>
			<section className="flex flex-col gap-1.5 rounded-lg border px-3 py-2 text-xs">
				<h3 className="font-medium">
					<Trans>Models</Trans>
				</h3>
				{models.length === 0 ? (
					<span className="text-muted-foreground">
						<Trans>The CLI picks its own model.</Trans>
					</span>
				) : (
					<ul className="flex flex-wrap gap-1">
						{models.map((model) => (
							<li
								key={model.id}
								className="rounded border px-1.5 py-0.5"
								title={model.id}
							>
								{model.label}
							</li>
						))}
					</ul>
				)}
			</section>
		</div>
	);
}
