export type AgentChoice = {
	/** Its entry in the provider list; tabs of one agent differ by login or 9Router upstream. */
	key?: string;
	presetId: string;
	/** An agent config with a tab of its own, such as 9Router. */
	configId?: string;
	iconId?: string;
	label: string;
	/** Short text next to the tab's icon, such as the login's name. */
	tabLabel?: string;
	models: { id: string; label: string }[];
};

/** A login of the chat's provider; picking another one moves the chat onto it. */
export type AccountChoice = {
	key: string;
	label: string;
	plan: string | null;
	current: boolean;
};

/** Other agents the chat can move to; picking one of their models hands the conversation over. */
export type AgentSwitcher = {
	currentPresetId: string;
	/** Set when the chat runs on an agent config with a tab of its own. */
	currentConfigId?: string;
	/** The tab of the entry the chat runs on, when the tabs have keys. */
	currentKey?: string;
	/** The agent config the chat runs on, such as 9Router, named next to its model. */
	via?: string;
	agents: AgentChoice[];
	/** Set when the chat's provider has more than one login and they are not tabs. */
	accounts?: AccountChoice[];
	onSwitch: (
		presetId: string,
		model: { id: string; label: string } | null,
		configId?: string,
		/** The tab picked from. */
		key?: string,
	) => void;
	onSwitchAccount?: (key: string) => void;
};
