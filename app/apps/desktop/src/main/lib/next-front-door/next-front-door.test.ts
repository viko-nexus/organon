import { describe, expect, it } from "bun:test";
import {
	HostBinaryMissingError,
	hostEnv,
	resolveHostBinary,
} from "./next-front-door";

const binary = "/App/Contents/Resources/resources/bin/organon-next-host";
const debugBinary = "/repo/app-rs/target/debug/organon-next-host";

function resolve(files: string[], isPackaged = true, devBinary = "") {
	return resolveHostBinary({
		isPackaged,
		resourcesPath: "/App/Contents/Resources",
		appPath: "/repo/app/apps/desktop",
		exists: (file) => files.includes(file),
		devBinary,
	});
}

describe("resolveHostBinary", () => {
	it("starts the shipped binary in a packaged build, whatever the dev setting", () => {
		expect(resolve([binary])).toBe(binary);
		expect(resolve([binary, "/dev/host"], true, "/dev/host")).toBe(binary);
	});

	it("starts ORGANON_DEV_FRONT_DOOR, else the debug build, in a dev app", () => {
		expect(resolve(["/dev/host"], false, "/dev/host")).toBe("/dev/host");
		expect(resolve([debugBinary], false)).toBe(debugBinary);
	});

	it("refuses to start without the binary, naming the path it looked at", () => {
		expect(() => resolve([])).toThrow(HostBinaryMissingError);
		expect(() => resolve([binary], false)).toThrow(debugBinary);
	});
});

describe("hostEnv", () => {
	it("keeps the host environment and adds the port, Node and the pty daemon", () => {
		expect(
			hostEnv(
				{ HOME: "/Users/me", HOST_SERVICE_SECRET: "s" },
				{
					port: 5000,
					nodePath: "/App/Contents/MacOS/Organon",
					appPath: "/App/Contents/Resources/app.asar",
					ptyDaemonScript:
						"/App/Contents/Resources/app.asar/dist/main/pty-daemon.js",
				},
			),
		).toEqual({
			HOME: "/Users/me",
			HOST_SERVICE_SECRET: "s",
			ORGANON_NEXT_HOST_PORT: "5000",
			ORGANON_NEXT_NODE: "/App/Contents/MacOS/Organon",
			ORGANON_NEXT_NODE_MODULES:
				"/App/Contents/Resources/app.asar/node_modules",
			ORGANON_PTY_DAEMON_SCRIPT_PATH:
				"/App/Contents/Resources/app.asar/dist/main/pty-daemon.js",
		});
	});
});
