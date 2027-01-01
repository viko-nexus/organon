import superjson from "superjson";

export interface HostCaller {
	query<T>(procedure: string, input: unknown): Promise<T>;
	mutation<T>(procedure: string, input: unknown): Promise<T>;
}

/** A failed host-service call, with the HTTP status and tRPC code it answered. */
export class HostCallError extends Error {
	constructor(
		readonly procedure: string,
		readonly status: number,
		readonly code: string | null,
		message: string,
		/** The failed run's reason, which the renderer shows. */
		readonly automationErrorCode: string | null = null,
	) {
		super(message);
		this.name = "HostCallError";
	}
}

const DEFAULT_TIMEOUT_MS = 90_000;

/** Calls this machine's host service over its loopback tRPC endpoint. */
export function createLocalHostCaller(
	connection: { port: number; secret: string },
	timeoutMs = DEFAULT_TIMEOUT_MS,
): HostCaller {
	const call = async <T>(
		procedure: string,
		input: unknown,
		method: "GET" | "POST",
	): Promise<T> => {
		const base = `http://127.0.0.1:${connection.port}/trpc/${procedure}`;
		const body = JSON.stringify(superjson.serialize(input));
		const url =
			method === "GET" ? `${base}?input=${encodeURIComponent(body)}` : base;
		let response: Response;
		try {
			response = await fetch(url, {
				method,
				headers: {
					authorization: `Bearer ${connection.secret}`,
					...(method === "POST" ? { "content-type": "application/json" } : {}),
				},
				body: method === "POST" ? body : undefined,
				signal: AbortSignal.timeout(timeoutMs),
			});
		} catch (error) {
			throw new HostCallError(
				procedure,
				0,
				"SERVICE_UNAVAILABLE",
				error instanceof Error ? error.message : String(error),
			);
		}
		const payload = (await response.json().catch(() => null)) as {
			result?: { data?: { json: unknown; meta?: unknown } };
			error?: {
				json?: {
					message?: string;
					data?: { code?: string; automationErrorCode?: string };
				};
			};
		} | null;
		if (!response.ok || payload?.error || !payload?.result?.data) {
			const error = payload?.error?.json;
			throw new HostCallError(
				procedure,
				response.status,
				error?.data?.code ?? null,
				error?.message ?? `${procedure} failed with HTTP ${response.status}`,
				error?.data?.automationErrorCode ?? null,
			);
		}
		return superjson.deserialize(
			payload.result.data as Parameters<typeof superjson.deserialize>[0],
		) as T;
	};
	return {
		query: (procedure, input) => call(procedure, input, "GET"),
		mutation: (procedure, input) => call(procedure, input, "POST"),
	};
}
