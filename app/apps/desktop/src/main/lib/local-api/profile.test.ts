import { describe, expect, test } from "bun:test";
import { createLocalIdentity } from "./identity";
import { createProfileProcedures } from "./profile";

const PNG = `data:image/png;base64,${Buffer.from("png bytes").toString("base64")}`;

function setup(shrink: (image: Buffer, mimeType: string) => string | null) {
	const identity = createLocalIdentity();
	let saves = 0;
	const procedures = createProfileProcedures(
		identity,
		() => {
			saves++;
		},
		shrink,
	);
	const call = (path: string, input: unknown) => {
		const procedure = procedures[path];
		if (!procedure) throw new Error(`no ${path}`);
		return procedure.resolve(input);
	};
	return { identity, call, saves: () => saves };
}

describe("user.updateProfile", () => {
	test("keeps a new name, trimmed", () => {
		const { identity, call, saves } = setup(() => null);
		call("user.updateProfile", { name: "  Eko  " });
		expect(identity.userName).toBe("Eko");
		expect(saves()).toBe(1);
	});

	test("refuses an empty or overlong name", () => {
		const { identity, call, saves } = setup(() => null);
		const before = identity.userName;
		expect(() => call("user.updateProfile", { name: "   " })).toThrow();
		expect(() =>
			call("user.updateProfile", { name: "x".repeat(101) }),
		).toThrow();
		expect(identity.userName).toBe(before);
		expect(saves()).toBe(0);
	});
});

describe("user.uploadAvatar", () => {
	test("keeps the shrunk image and returns it as the url", () => {
		const seen: Array<[string, string]> = [];
		const { identity, call, saves } = setup((image, mimeType) => {
			seen.push([image.toString(), mimeType]);
			return "data:image/png;base64,c21hbGw=";
		});
		expect(
			call("user.uploadAvatar", {
				fileData: PNG,
				fileName: "avatar.png",
				mimeType: "image/png",
			}),
		).toEqual({ url: "data:image/png;base64,c21hbGw=" });
		expect(seen).toEqual([["png bytes", "image/png"]]);
		expect(identity.userImage).toBe("data:image/png;base64,c21hbGw=");
		expect(saves()).toBe(1);
	});

	test("refuses a file that is not a picture or cannot be read", () => {
		const { identity, call, saves } = setup(() => null);
		expect(() =>
			call("user.uploadAvatar", {
				fileData: "data:text/html;base64,PGI+",
				fileName: "avatar.html",
				mimeType: "text/html",
			}),
		).toThrow();
		expect(() =>
			call("user.uploadAvatar", {
				fileData: PNG,
				fileName: "avatar.png",
				mimeType: "image/png",
			}),
		).toThrow();
		expect(identity.userImage ?? null).toBeNull();
		expect(saves()).toBe(0);
	});
});
