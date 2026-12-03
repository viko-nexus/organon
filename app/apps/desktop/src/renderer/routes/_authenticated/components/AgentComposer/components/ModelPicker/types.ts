export type AgentChoice = {
	presetId: string;
	/** An agent config with a tab of its own, such as 9Router. */
	configId?: string;
	iconId?: string;
	label: string;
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
	/** The agent config the chat runs on, such as 9Router, named next to its model. */
	via?: string;
	agents: AgentChoice[];
	/** Set when the chat's provider has more than one login. */
	accounts?: AccountChoice[];
	onSwitch: (
		presetId: string,
		model: { id: string; label: string } | null,
		configId?: string,
	) => void;
	onSwitchAccount?: (key: string) => void;
};
