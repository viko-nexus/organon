import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import type { Server } from "node:http";
import type { AddressInfo } from "node:net";
import {
	createTRPCClient,
	httpBatchLink,
	httpBatchStreamLink,
	TRPCClientError,
} from "@trpc/client";
import type { AnyRouter } from "@trpc/server";
import superjson from "superjson";
import { createLocalIdentity } from "./identity";
import { verifyJwt } from "./jwt";
import { createProfileProcedures } from "./profile";
import { startLocalApiServer } from "./server";

const identity = createLocalIdentity();
let saves = 0;
let server: Server;
let base: string;

beforeAll(async () => {
	const persist = () => {
		saves++;
	};
	server = await startLocalApiServer(
		identity,
		"http://127.0.0.1:0",
		persist,
		createProfileProcedures(identity, persist, (image, mimeType) =>
			image.length > 0
				? `data:${mimeType};base64,${image.toString("base64")}`
				: null,
		),
	);
	base = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
});

afterAll(() => {
	server.close();
});

const auth = (token = identity.token) => ({ authorization: `Bearer ${token}` });

function client(
	link: "batch" | "stream",
	headers: Record<string, string>,
	// biome-ignore lint/suspicious/noExplicitAny: the local router has no static type
): any {
	const options = { url: `${base}/api/trpc`, transformer: superjson, headers };
	return createTRPCClient({
		links: [
			link === "batch" ? httpBatchLink(options) : httpBatchStreamLink(options),
		],
	});
}

describe("local API auth routes", () => {
	test("get-session needs the local token and echoes it back", async () => {
		const none = await fetch(`${base}/api/auth/get-session`);
		expect(await none.json()).toBeNull();

		const res = await fetch(`${base}/api/auth/get-session`, {
			headers: auth(),
		});
		const body = await res.json();
		expect(body.user.id).toBe(identity.userId);
		expect(body.user.onboardedAt).toBeNull();
		expect(body.session.token).toBe(identity.token);
		expect(body.session.activeOrganizationId).toBe(identity.organizationId);
		expect(body.session.organizationIds).toEqual([identity.organizationId]);
	});

	test("token returns a JWT signed with the local secret", async () => {
		const res = await fetch(`${base}/api/auth/token`, { headers: auth() });
		const { token } = await res.json();
		const payload = verifyJwt(token, identity.jwtSecret);
		expect(payload?.sub).toBe(identity.userId);
		expect((await fetch(`${base}/api/auth/token`)).status).toBe(401);
	});

	test("desktop notices never require an update", async () => {
		const res = await fetch(`${base}/api/desktop/version`);
		expect(await res.json()).toEqual({
			minimumVersion: "0.0.0",
			message: "",
			notices: [],
		});
	});
});

describe("local API tRPC", () => {
	test("answers batched queries with superjson, as the renderer calls them", async () => {
		for (const link of ["batch", "stream"] as const) {
			const trpc = client(link, auth());
			const [organization, list] = await Promise.all([
				trpc.user.myOrganization.query(),
				trpc.organization.list.query(),
			]);
			expect(organization.id).toBe(identity.organizationId);
			expect(organization.createdAt).toBeInstanceOf(Date);
			expect(list).toHaveLength(1);
		}
	});

	test("accepts a JWT it minted, as the host service sends", async () => {
		const res = await fetch(`${base}/api/auth/token`, { headers: auth() });
		const { token } = await res.json();
		const trpc = client("batch", auth(token));
		const org = await trpc.organization.getByIdFromJwt.query({
			id: identity.organizationId,
		});
		expect(org.name).toBe(identity.organizationName);
		expect(await trpc.analytics.captureEvent.mutate({ event: "x" })).toBeNull();
	});

	test("refuses calls without the local token", async () => {
		const trpc = client("batch", {});
		const error = await trpc.user.me.query().catch((e: unknown) => e);
		expect(error).toBeInstanceOf(TRPCClientError);
		expect((error as TRPCClientError<AnyRouter>).data?.code).toBe(
			"UNAUTHORIZED",
		);
	});

	test("onboarding runs once and its choices are kept", async () => {
		const trpc = client("batch", auth());
		expect(await trpc.userSettings.get.query()).toEqual({
			experimentalChat: false,
		});
		expect(
			await trpc.userSettings.update.mutate({ experimentalChat: true }),
		).toEqual({ experimentalChat: true });
		await trpc.user.updateLocale.mutate({ locale: "id" });
		const done = await trpc.user.completeOnboarding.mutate();
		expect(done.onboardedAt).toBeInstanceOf(Date);
		const session = await (
			await fetch(`${base}/api/auth/get-session`, { headers: auth() })
		).json();
		expect(session.user.onboardedAt).toBeTruthy();
		expect(session.user.locale).toBe("id");
		expect(saves).toBe(3);
	});

	test("a new name and picture show in the session and the member list", async () => {
		const trpc = client("batch", auth());
		await trpc.user.updateProfile.mutate({ name: "Eko" });
		const picture = `data:image/png;base64,${Buffer.from("p").toString("base64")}`;
		const { url } = await trpc.user.uploadAvatar.mutate({
			fileData: picture,
			fileName: "avatar.png",
			mimeType: "image/png",
		});
		const session = await (
			await fetch(`${base}/api/auth/get-session`, { headers: auth() })
		).json();
		expect(session.user.name).toBe("Eko");
		expect(session.user.image).toBe(url);
		const [member] = await trpc.organization.listMembers.query();
		expect(member.user).toMatchObject({ name: "Eko", image: url });
		const organization = await (
			await fetch(`${base}/api/auth/organization/get-full-organization`, {
				headers: auth(),
			})
		).json();
		expect(organization.members[0].user).toMatchObject({
			name: "Eko",
			image: url,
		});
	});

	test("no integration is connected, so the automation editor stops asking", async () => {
		const trpc = client("stream", auth());
		expect(
			await trpc.integration.connectionStatus.query({ organizationId: "org" }),
		).toEqual({});
	});

	test("unknown procedures fail as not found", async () => {
		const trpc = client("batch", auth());
		const error = await trpc.billing.checkout
			.mutate({})
			.catch((e: unknown) => e);
		expect((error as TRPCClientError<AnyRouter>).data?.code).toBe("NOT_FOUND");
	});
});
