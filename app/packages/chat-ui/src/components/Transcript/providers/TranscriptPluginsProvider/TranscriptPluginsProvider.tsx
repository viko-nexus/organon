import { createContext, useContext } from "react";
export interface PluginMentionOption {
	/** Manifest name; doubles as the handle the agent receives (`@linear`). */
	name: string;
	displayName: string;
	description: string;
}

const TranscriptPluginsContext = createContext<readonly PluginMentionOption[]>(
	[],
);

export const TranscriptPluginsProvider = TranscriptPluginsContext.Provider;

export function useTranscriptPlugins(): readonly PluginMentionOption[] {
	return useContext(TranscriptPluginsContext);
}
