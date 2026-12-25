import { mock } from "bun:test";
import { GlobalRegistrator } from "@happy-dom/global-registrator";

// Every DOM test gets a document, as in the desktop, so none passes only by test order.
if (!GlobalRegistrator.isRegistered) GlobalRegistrator.register();

type MessageDescriptor = {
	id?: string;
	message?: string;
	values?: Record<string, unknown>;
};

const renderMessage = (descriptor: MessageDescriptor): string => {
	let text = descriptor.message ?? descriptor.id ?? "";
	for (const [key, value] of Object.entries(descriptor.values ?? {})) {
		text = text.replaceAll(`{${key}}`, String(value));
	}
	return text;
};

const pickPluralBranch = (
	value: number,
	branches: Record<string, unknown>,
): unknown => {
	const branch =
		value === 1 && branches.one !== undefined ? branches.one : branches.other;
	return typeof branch === "string"
		? branch.replaceAll("#", String(value))
		: branch;
};

mock.module("@lingui/react/macro", () => ({
	Trans: ({ children }: { children?: unknown }) => children,
	Plural: ({ value, ...branches }: { value: number }) =>
		pickPluralBranch(value, branches),
	Select: ({ value, ...branches }: { value: string }) =>
		(branches as Record<string, unknown>)[value] ??
		(branches as Record<string, unknown>).other,
	SelectOrdinal: ({ value, ...branches }: { value: number }) =>
		pickPluralBranch(value, branches),
	useLingui: () => ({
		t: (
			descriptor: MessageDescriptor | TemplateStringsArray,
			...values: unknown[]
		) =>
			Array.isArray(descriptor)
				? String.raw({ raw: descriptor }, ...values)
				: renderMessage(descriptor as MessageDescriptor),
		i18n: { _: (descriptor: MessageDescriptor) => renderMessage(descriptor) },
	}),
}));

mock.module("@lingui/core/macro", () => ({
	msg: (descriptor: MessageDescriptor) => descriptor,
	t: (descriptor: MessageDescriptor) => renderMessage(descriptor),
	plural: (value: number, branches: Record<string, string>) =>
		String(pickPluralBranch(value, branches)),
}));

// The compiled macro turns `message: `${minutes}m`` into "{minutes}m" plus
// matching `values`, so the catalog stores placeholders. The shim above runs
// on uncompiled source, where the template is already interpolated and no
// values exist — a real `i18n._` would then find the catalog's placeholder
// message and render it empty. Resolve descriptors from their own message in
// tests so assertions see the English defaults.
const realI18nModule = await import("@organon/i18n");
// Proxy rather than spread: `i18n` is a class instance, so `load`/`activate`
// live on the prototype and a spread would drop them.
const testI18n = new Proxy(realI18nModule.i18n, {
	get(target, prop, receiver) {
		if (prop === "_") {
			return (
				descriptor: MessageDescriptor | string,
				values?: Record<string, unknown>,
			) =>
				typeof descriptor === "string"
					? descriptor
					: renderMessage({
							...descriptor,
							values: values ?? descriptor.values,
						});
		}
		const value = Reflect.get(target, prop, receiver);
		return typeof value === "function" ? value.bind(target) : value;
	},
});
mock.module("@organon/i18n", () => ({ ...realI18nModule, i18n: testI18n }));

// Components that read the locale from `@lingui/react` render without the
// app's I18nProvider, as in the desktop's test setup.
const realLinguiReact = await import("@lingui/react");
mock.module("@lingui/react", () => ({
	...realLinguiReact,
	useLingui: () => ({ i18n: testI18n, _: testI18n._ }),
}));
