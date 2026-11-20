/*
 * Adapted from Ferdium's notificationsClassDefinition
 * (src/webview/notifications.ts), https://github.com/ferdium/ferdium-app,
 * Apache-2.0.
 * Changes for Organon: a function run with executeInMainWorld instead of a
 * string, only plain fields cross the bridge, and click listeners added with
 * addEventListener are called too.
 *
 * This runs in the page's world, so it must not use anything from outside its
 * own body.
 */
export function installNotificationShim(bridgeName: string): void {
	type Bridge = {
		displayNotification: (title: string, options: object) => Promise<boolean>;
	};
	type Listener = (event: { type: string; target: unknown }) => void;
	const pageWindow = window as unknown as Record<string, unknown> & {
		Notification: { prototype: object };
		ServiceWorkerRegistration?: { prototype: Record<string, unknown> };
	};
	const bridge = pageWindow[bridgeName] as Bridge | undefined;
	if (!bridge || typeof bridge.displayNotification !== "function") return;

	const plainOptions = (options: unknown) => {
		const source = (options ?? {}) as Record<string, unknown>;
		const result: Record<string, string> = {};
		for (const key of ["body", "tag", "icon"]) {
			if (typeof source[key] === "string") result[key] = source[key] as string;
		}
		return result;
	};

	class WrapNotification {
		onclick: Listener | null = null;
		onclose: Listener | null = null;
		private listeners: Listener[] = [];

		constructor(title = "", options: unknown = {}) {
			bridge
				?.displayNotification(String(title), plainOptions(options))
				.then((clicked) => {
					if (!clicked) return;
					const event = { type: "click", target: this };
					this.onclick?.(event);
					for (const listener of this.listeners) listener(event);
				})
				.catch(() => {});
		}

		addEventListener(type: string, listener: Listener): void {
			if (type === "click") this.listeners.push(listener);
		}

		removeEventListener(type: string, listener: Listener): void {
			if (type !== "click") return;
			this.listeners = this.listeners.filter((item) => item !== listener);
		}

		close(): void {
			this.onclick = null;
			this.listeners = [];
		}

		static requestPermission(callback?: (permission: string) => void) {
			if (typeof callback === "function") callback("granted");
			return Promise.resolve("granted");
		}
	}
	Object.defineProperty(WrapNotification, "permission", {
		get: () => "granted",
	});
	Object.setPrototypeOf(
		WrapNotification.prototype,
		pageWindow.Notification.prototype,
	);
	pageWindow.Notification = WrapNotification as unknown as {
		prototype: object;
	};

	const registration = pageWindow.ServiceWorkerRegistration;
	if (registration) {
		registration.prototype.showNotification = (
			title = "",
			options: { body?: string } = {},
		) => {
			new WrapNotification(title, { body: options.body });
			return Promise.resolve();
		};
	}
}
