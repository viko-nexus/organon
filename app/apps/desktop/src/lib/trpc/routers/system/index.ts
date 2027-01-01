import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { TRPCError } from "@trpc/server";
import { publicProcedure, router } from "../..";

const execFileAsync = promisify(execFile);

// macOS cuts the process name to 15 characters ("Install Command"), so pgrep matches the path.
const COMMAND_LINE_TOOLS_INSTALLER_PATH =
	"/System/Library/CoreServices/Install Command Line Developer Tools.app/";

const COMMAND_LINE_TOOLS_INSTALLER_BUNDLE_ID =
	"com.apple.dt.CommandLineTools.installondemand";

/**
 * Apple's installer opens behind the focused app (Organon), where a new user
 * never sees it. Wait for its process, then activate it. Running
 * `xcode-select --install` again does not raise an open installer; this does.
 */
async function bringInstallerToFront(): Promise<void> {
	for (let attempt = 0; attempt < 20; attempt++) {
		try {
			await execFileAsync("/usr/bin/pgrep", [
				"-f",
				COMMAND_LINE_TOOLS_INSTALLER_PATH,
			]);
			await execFileAsync("/usr/bin/open", [
				"-b",
				COMMAND_LINE_TOOLS_INSTALLER_BUNDLE_ID,
			]);
			return;
		} catch {
			await new Promise((resolve) => setTimeout(resolve, 250));
		}
	}
}

export type InstallCommandLineToolsResult =
	| { status: "requested" }
	| { status: "already-installed" };

async function installCommandLineTools(): Promise<InstallCommandLineToolsResult> {
	if (process.platform !== "darwin") {
		throw new TRPCError({
			code: "PRECONDITION_FAILED",
			message: "Command Line Tools are only available on macOS.",
		});
	}
	try {
		// Returns as soon as Apple's installer window is requested; the install
		// itself runs in that window.
		await execFileAsync("/usr/bin/xcode-select", ["--install"], {
			timeout: 10_000,
		});
		await bringInstallerToFront();
		return { status: "requested" };
	} catch (error) {
		const stderr =
			error && typeof error === "object" && "stderr" in error
				? String(error.stderr)
				: "";
		// "xcode-select: error: command line tools are already installed, use
		// "Software Update" in System Settings to install updates"
		if (/already installed/i.test(stderr)) {
			return { status: "already-installed" };
		}
		const reason = stderr
			.split("\n")
			.map((line) => line.replace(/^xcode-select: (?:error|note): /, "").trim())
			.find(Boolean);
		throw new TRPCError({
			code: "INTERNAL_SERVER_ERROR",
			message: reason ?? "xcode-select --install failed.",
			cause: error,
		});
	}
}

export const createSystemRouter = () => {
	return router({
		installCommandLineTools: publicProcedure.mutation(installCommandLineTools),
	});
};

export type SystemRouter = ReturnType<typeof createSystemRouter>;
