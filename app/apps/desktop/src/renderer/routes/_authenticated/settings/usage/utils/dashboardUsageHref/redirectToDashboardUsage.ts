import { type ParsedLocation, redirect } from "@tanstack/react-router";
import { dashboardUsageHref } from "./dashboardUsageHref";

/** `beforeLoad` of every old /settings/usage route. */
export function redirectToDashboardUsage({
	location,
}: {
	location: ParsedLocation;
}): never {
	throw redirect({ href: dashboardUsageHref(location.href), replace: true });
}
