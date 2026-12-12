import { createFileRoute, redirect } from "@tanstack/react-router";

export const Route = createFileRoute("/_authenticated/settings/memory/")({
	beforeLoad: () => {
		throw redirect({ to: "/settings/behavior", replace: true });
	},
});
