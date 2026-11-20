import { afterAll, afterEach, expect, test } from "bun:test";
import type { HostAgentConfig } from "@organon/host-service/settings";

const reactActGlobal = globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean };
const previousActEnvironment = reactActGlobal.IS_REACT_ACT_ENVIRONMENT;
reactActGlobal.IS_REACT_ACT_ENVIRONMENT = true;
const { cleanup, fireEvent, render } = await import("@testing-library/react");
const { ProviderRoles } = await import("./ProviderRoles");

afterEach(cleanup);
afterAll(() => {
	reactActGlobal.IS_REACT_ACT_ENVIRONMENT = previousActEnvironment;
});

const provider = { id: "agy-1", label: "Antigravity" } as HostAgentConfig;

test("says a provider that cannot run agents cannot, instead of pointing to the agent pages", () => {
	const view = render(
		<ProviderRoles
			provider={provider}
			roles={[]}
			canRunAgents={false}
			missingActiveAgents={2}
			onRunAll={() => {}}
			onSelectRole={() => {}}
		/>,
	);
	expect(view.container.textContent).toContain(
		"Antigravity cannot run agents yet",
	);
	expect(view.container.textContent).not.toContain("under Agents");
});

test("points a provider that can run agents to the agent pages", () => {
	const view = render(
		<ProviderRoles
			provider={{ ...provider, label: "Claude" }}
			roles={[]}
			canRunAgents
			missingActiveAgents={0}
			onRunAll={() => {}}
			onSelectRole={() => {}}
		/>,
	);
	expect(view.container.textContent).toContain("No agent runs on Claude");
	expect(
		view.queryByRole("button", { name: /Run all active agents/ }),
	).toBeNull();
});

test("runs every active agent here with one click, where the provider can run them", () => {
	let runs = 0;
	const view = render(
		<ProviderRoles
			provider={{ ...provider, label: "Claude" }}
			roles={[]}
			canRunAgents
			missingActiveAgents={5}
			onRunAll={() => {
				runs += 1;
			}}
			onSelectRole={() => {}}
		/>,
	);
	fireEvent.click(view.getByRole("button", { name: /Run all active agents/ }));
	expect(runs).toBe(1);
});

test("offers no run-all button on a provider that cannot run agents", () => {
	const view = render(
		<ProviderRoles
			provider={provider}
			roles={[]}
			canRunAgents={false}
			missingActiveAgents={5}
			onRunAll={() => {}}
			onSelectRole={() => {}}
		/>,
	);
	expect(
		view.queryByRole("button", { name: /Run all active agents/ }),
	).toBeNull();
});
