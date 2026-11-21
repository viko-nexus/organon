/** What `app.getLoginItemSettings()` reports; `status` is macOS 13+ only. */
export interface LoginItemReport {
	openAtLogin: boolean;
	status?: string;
}

export interface OpenAtLoginState {
	enabled: boolean;
	/** macOS registered the item but waits for the owner in System Settings. */
	needsApproval: boolean;
}

export function openAtLoginState(report: LoginItemReport): OpenAtLoginState {
	if (report.status === "requires-approval") {
		return { enabled: false, needsApproval: true };
	}
	return {
		enabled:
			report.status === undefined
				? report.openAtLogin
				: report.status === "enabled",
		needsApproval: false,
	};
}
