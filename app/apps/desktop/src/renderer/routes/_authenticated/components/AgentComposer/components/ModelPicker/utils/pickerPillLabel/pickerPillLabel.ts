/** "Provider · via · model": the provider first, so a switch is visible at a glance. */
export function pickerPillLabel({
	agentLabel,
	via,
	modelLabel,
}: {
	agentLabel?: string;
	via?: string;
	modelLabel?: string;
}): string {
	return [
		agentLabel,
		via && agentLabel?.startsWith(via) ? undefined : via,
		modelLabel === agentLabel ? undefined : modelLabel,
	]
		.filter(Boolean)
		.join(" · ");
}
