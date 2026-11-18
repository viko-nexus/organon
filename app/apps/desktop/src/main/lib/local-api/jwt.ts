import { createHmac, timingSafeEqual } from "node:crypto";

const HEADER = Buffer.from(
	JSON.stringify({ alg: "HS256", typ: "JWT" }),
).toString("base64url");

function sign(data: string, secret: string): string {
	return createHmac("sha256", secret).update(data).digest("base64url");
}

export function signJwt(
	payload: Record<string, unknown>,
	secret: string,
): string {
	const body = Buffer.from(JSON.stringify(payload)).toString("base64url");
	return `${HEADER}.${body}.${sign(`${HEADER}.${body}`, secret)}`;
}

/** The payload of a token this server signed and that has not expired, else null. */
export function verifyJwt(
	token: string,
	secret: string,
	nowSeconds = Math.floor(Date.now() / 1000),
): Record<string, unknown> | null {
	const parts = token.split(".");
	if (parts.length !== 3) return null;
	const [header, body, signature] = parts as [string, string, string];
	const expected = Buffer.from(sign(`${header}.${body}`, secret));
	const actual = Buffer.from(signature);
	if (expected.length !== actual.length || !timingSafeEqual(expected, actual)) {
		return null;
	}
	try {
		const payload = JSON.parse(Buffer.from(body, "base64url").toString("utf8"));
		if (typeof payload.exp === "number" && payload.exp <= nowSeconds)
			return null;
		return payload;
	} catch {
		return null;
	}
}
