const requests = new WeakMap<object, number>();

export function guardFileViewChange(
	owner: object,
	confirm: () => boolean | Promise<boolean>,
	commit: () => void,
): boolean | Promise<boolean> {
	const request = (requests.get(owner) ?? 0) + 1;
	requests.set(owner, request);
	const apply = (allowed: boolean) => {
		if (!allowed || requests.get(owner) !== request) return false;
		commit();
		return true;
	};
	const allowed = confirm();
	return allowed instanceof Promise ? allowed.then(apply) : apply(allowed);
}
