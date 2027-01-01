import { afterAll, afterEach, describe, expect, test } from "bun:test";

const reactActGlobal = globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean };
const previousActEnvironment = reactActGlobal.IS_REACT_ACT_ENVIRONMENT;
reactActGlobal.IS_REACT_ACT_ENVIRONMENT = true;
const { cleanup, fireEvent, render, waitFor } = await import(
	"@testing-library/react"
);
const { QueryClient, QueryClientProvider } = await import(
	"@tanstack/react-query"
);
const { initTRPC } = await import("@trpc/server");
const { fetchRequestHandler } = await import("@trpc/server/adapters/fetch");
const { default: superjson } = await import("superjson");
const { setLocalHostUrl } = await import("renderer/lib/host-service-client");
const { SafeImage } = await import("./SafeImage");

const ATTACHMENT =
	"https://github.com/user-attachments/assets/eba1526e-7388-4ed6-b058-c2ffcca091dd";
const SIGNED = "https://signed.example/shot.png";

// A stand-in for this machine's host, which signs attachments.
let signedUrl: string | null = null;
let asked: unknown[] = [];
const t = initTRPC.create({ transformer: superjson });
const hostRouter = t.router({
	viewerGithub: t.router({
		getAttachmentUrl: t.procedure
			.input((value) => value as { url: string })
			.query(({ input }) => {
				asked.push(input);
				return { url: signedUrl };
			}),
	}),
});
const host = Bun.serve({
	port: 0,
	hostname: "127.0.0.1",
	fetch: (req) =>
		fetchRequestHandler({
			endpoint: "/trpc",
			req,
			router: hostRouter,
			createContext: () => ({}),
		}),
});
setLocalHostUrl(`http://127.0.0.1:${host.port}`);

afterEach(cleanup);
afterAll(() => {
	setLocalHostUrl(null);
	host.stop(true);
	reactActGlobal.IS_REACT_ACT_ENVIRONMENT = previousActEnvironment;
});

function renderImage(
	src: string,
	signed: string | null,
	queryClient = new QueryClient(),
) {
	signedUrl = signed;
	asked = [];
	const view = render(
		<QueryClientProvider client={queryClient}>
			<SafeImage src={src} alt="shot" />
		</QueryClientProvider>,
	);
	return { view, asked: () => asked };
}

describe("SafeImage on the web", () => {
	test("a private repository's attachment reloads from GitHub's signed URL", async () => {
		const { view, asked } = renderImage(ATTACHMENT, SIGNED);
		const image = view.getByAltText("shot");
		expect(image.getAttribute("src")).toBe(ATTACHMENT);
		expect(asked()).toEqual([]);

		fireEvent.error(image);
		await waitFor(() =>
			expect(view.getByAltText("shot").getAttribute("src")).toBe(SIGNED),
		);
		expect(asked()).toEqual([{ url: ATTACHMENT }]);
	});

	test("an attachment GitHub won't sign shows the could-not-load placeholder", async () => {
		const { view } = renderImage(ATTACHMENT, null);
		fireEvent.error(view.getByAltText("shot"));
		await waitFor(() => view.getByText("Could not load image"));
	});

	test("after a lookup finds no login, the next mount asks again", async () => {
		const queryClient = new QueryClient();
		const before = renderImage(ATTACHMENT, null, queryClient);
		fireEvent.error(before.view.getByAltText("shot"));
		await waitFor(() => before.view.getByText("Could not load image"));
		before.view.unmount();

		const after = renderImage(ATTACHMENT, SIGNED, queryClient);
		fireEvent.error(after.view.getByAltText("shot"));
		await waitFor(() =>
			expect(after.view.getByAltText("shot").getAttribute("src")).toBe(SIGNED),
		);
	});

	test("any other web image that fails shows the placeholder without asking GitHub", async () => {
		const { view, asked } = renderImage("https://example.com/x.png", SIGNED);
		fireEvent.error(view.getByAltText("shot"));
		await waitFor(() => view.getByText("Could not load image"));
		expect(asked()).toEqual([]);
	});
});
