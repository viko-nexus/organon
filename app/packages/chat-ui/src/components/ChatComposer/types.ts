export type ComposerTarget = {
	name: string;
	disabledReason?: string;
	onStop?: () => void;
};
