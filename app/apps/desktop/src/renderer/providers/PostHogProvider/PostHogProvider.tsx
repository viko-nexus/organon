import type React from "react";

interface PostHogProviderProps {
	children: React.ReactNode;
}

/** Organon sends no analytics, so this provider only renders its children. */
export function PostHogProvider({ children }: PostHogProviderProps) {
	return <>{children}</>;
}
