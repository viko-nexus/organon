/**
 * Organon sends no analytics. These calls are kept so callers need no
 * changes, and they do nothing.
 */
export function setUserId(_id: string | null): void {}

export function track(
	_event: string,
	_properties?: Record<string, unknown>,
): void {}
