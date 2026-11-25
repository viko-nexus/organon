import { describe, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import {
	buildV2TerminalEnv,
	getShellBootstrapEnv,
	getShellLaunchArgs,
	getTerminalBaseEnv,
	initTerminalBaseEnv,
	initTerminalBaseEnvFromShell,
	normalizeUtf8Locale,
	resetTerminalBaseEnvForTests,
	resolveLaunchShell,
	shellLaunchExpectsReadyMarker,
	stripTerminalRuntimeEnv,
	terminalBaseEnvRecoveryForTests,
} from "./env";

// ── resolveLaunchShell ───────────────────────────────────────────────

describe("resolveLaunchShell", () => {
	test("prefers the configured account shell over inherited SHELL", () => {
		expect(
			resolveLaunchShell(
				{ SHELL: "/bin/bash" },
				{ accountShell: "/opt/homebrew/bin/fish", platform: "darwin" },
			),
		).toBe("/opt/homebrew/bin/fish");
	});

	test("falls back to SHELL from base env when account shell is unavailable", () => {
		expect(
			resolveLaunchShell(
				{ SHELL: "/usr/local/bin/fish" },
				{ accountShell: null, platform: "darwin" },
			),
		).toBe("/usr/local/bin/fish");
	});

	test("falls back to /bin/sh when SHELL is absent", () => {
		expect(
			resolveLaunchShell({}, { accountShell: null, platform: "darwin" }),
		).toBe("/bin/sh");
	});

	test("does not default to /bin/zsh", () => {
		expect(
			resolveLaunchShell({}, { accountShell: null, platform: "darwin" }),
		).not.toBe("/bin/zsh");
	});
});

// ── normalizeUtf8Locale ──────────────────────────────────────────────

describe("normalizeUtf8Locale", () => {
	test("LC_ALL takes precedence over LANG (POSIX)", () => {
		expect(
			normalizeUtf8Locale({ LC_ALL: "fr_FR.UTF-8", LANG: "en_US.UTF-8" }),
		).toBe("fr_FR.UTF-8");
	});

	test("falls back to LANG when LC_ALL is absent", () => {
		expect(normalizeUtf8Locale({ LANG: "ja_JP.UTF-8" })).toBe("ja_JP.UTF-8");
	});

	test("matches case-insensitive utf8 variants", () => {
		expect(normalizeUtf8Locale({ LANG: "en_US.utf8" })).toBe("en_US.utf8");
		expect(normalizeUtf8Locale({ LC_ALL: "C.UTF8" })).toBe("C.UTF8");
	});

	test("defaults to en_US.UTF-8", () => {
		expect(normalizeUtf8Locale({})).toBe("en_US.UTF-8");
	});

	test("ignores non-UTF-8 locales", () => {
		expect(normalizeUtf8Locale({ LANG: "C", LC_ALL: "POSIX" })).toBe(
			"en_US.UTF-8",
		);
	});
});

// ── stripTerminalRuntimeEnv ──────────────────────────────────────────

describe("stripTerminalRuntimeEnv", () => {
	const secretsEnv: Record<string, string> = {
		// Host-service runtime keys that must not leak
		AUTH_TOKEN: "secret-token",
		ORGANON_AUTH_CONFIG_PATH: "/Users/test/.organon/config.json",
		HOST_SERVICE_SECRET: "secret",
		ORGANIZATION_ID: "org-123",
		HOST_CLIENT_ID: "device-abc",
		HOST_NAME: "My Mac",
		ELECTRON_RUN_AS_NODE: "1",
		HOST_DB_PATH: "/tmp/host.db",
		HOST_MANIFEST_DIR: "/tmp/manifests",
		HOST_MIGRATIONS_PATH: "/tmp/migrations",
		HOST_SERVICE_VERSION: "1.2.3",
		KEEP_ALIVE_AFTER_PARENT: "1",
		ORGANON_API_URL: "https://api.example.com",
		DESKTOP_VITE_PORT: "5173",
		// Node/app keys
		NODE_ENV: "development",
		NODE_OPTIONS: "--max-old-space-size=4096",
		NODE_PATH: "/some/path",
		// Dev-runner and Electron runtime vars
		npm_package_name: "organon",
		npm_config_registry: "https://registry.npmjs.org",
		npm_lifecycle_event: "dev",
		ELECTRON_ENABLE_LOGGING: "1",
		// Build-tool prefix keys
		VITE_API_URL: "http://localhost:3000",
		NEXT_PUBLIC_KEY: "pk_123",
		TURBO_TEAM: "my-team",
		// Legacy ORGANON_* vars that should be stripped
		ORGANON_PANE_ID: "pane-1",
		ORGANON_TAB_ID: "tab-1",
		ORGANON_PORT: "51741",
		ORGANON_HOOK_VERSION: "2",
		ORGANON_WORKSPACE_NAME: "my-ws",
		// Auth refresh tokens inherited from parent (CLI/desktop) env
		OAUTH_REFRESH_TOKEN: "oauth-refresh-secret",
		ORGANON_REFRESH_TOKEN: "organon-refresh-secret",
		// Keys that SHOULD survive
		HOME: "/Users/test",
		PATH: "/usr/bin:/usr/local/bin",
		SHELL: "/bin/zsh",
		EDITOR: "vim",
		ORGANON_HOME_DIR: "/Users/test/.organon",
	};

	test("app/runtime secrets do not reach PTY env", () => {
		const result = stripTerminalRuntimeEnv(secretsEnv);
		expect(result.AUTH_TOKEN).toBeUndefined();
		expect(result.ORGANON_AUTH_CONFIG_PATH).toBeUndefined();
		expect(result.HOST_SERVICE_SECRET).toBeUndefined();
		expect(result.ORGANIZATION_ID).toBeUndefined();
		expect(result.HOST_CLIENT_ID).toBeUndefined();
		expect(result.ELECTRON_RUN_AS_NODE).toBeUndefined();
		expect(result.HOST_DB_PATH).toBeUndefined();
		expect(result.ORGANON_API_URL).toBeUndefined();
		expect(result.DESKTOP_VITE_PORT).toBeUndefined();
	});

	test("host-service control vars do not reach PTY env", () => {
		const result = stripTerminalRuntimeEnv(secretsEnv);
		expect(result.HOST_MANIFEST_DIR).toBeUndefined();
		expect(result.HOST_MIGRATIONS_PATH).toBeUndefined();
		expect(result.HOST_SERVICE_VERSION).toBeUndefined();
		expect(result.KEEP_ALIVE_AFTER_PARENT).toBeUndefined();
		expect(result.HOST_NAME).toBeUndefined();
	});

	test("Node/app keys are stripped", () => {
		const result = stripTerminalRuntimeEnv(secretsEnv);
		expect(result.NODE_ENV).toBeUndefined();
		expect(result.NODE_OPTIONS).toBeUndefined();
		expect(result.NODE_PATH).toBeUndefined();
	});

	test("dev-runner and Electron runtime vars do not reach PTY env", () => {
		const result = stripTerminalRuntimeEnv(secretsEnv);
		expect(result.npm_package_name).toBeUndefined();
		expect(result.npm_config_registry).toBeUndefined();
		expect(result.npm_lifecycle_event).toBeUndefined();
		expect(result.ELECTRON_ENABLE_LOGGING).toBeUndefined();
	});

	test("refresh tokens do not reach PTY env", () => {
		const result = stripTerminalRuntimeEnv(secretsEnv);
		expect(result.OAUTH_REFRESH_TOKEN).toBeUndefined();
		expect(result.ORGANON_REFRESH_TOKEN).toBeUndefined();
	});

	test("HOST_* prefix is stripped, DESKTOP_* exact keys only", () => {
		const env: Record<string, string> = {
			// HOST_* prefix: all stripped (including HOST_CLIENT_ID, HOST_NAME)
			HOST_DB_PATH: "/tmp/db",
			HOST_MANIFEST_DIR: "/tmp/manifests",
			HOST_SERVICE_SECRET: "secret",
			HOST_CLIENT_ID: "abc",
			HOST_NAME: "Mac",
			// DESKTOP_*: only our exact key stripped
			DESKTOP_VITE_PORT: "5173",
			// Legitimate Linux desktop vars: must survive
			DESKTOP_SESSION: "gnome",
			DESKTOP_STARTUP_ID: "startup-123",
			HOME: "/Users/test",
		};
		const result = stripTerminalRuntimeEnv(env);
		expect(result.HOST_DB_PATH).toBeUndefined();
		expect(result.HOST_MANIFEST_DIR).toBeUndefined();
		expect(result.HOST_SERVICE_SECRET).toBeUndefined();
		expect(result.DESKTOP_VITE_PORT).toBeUndefined();
		expect(result.HOST_CLIENT_ID).toBeUndefined();
		expect(result.HOST_NAME).toBeUndefined();
		// Linux desktop vars preserved
		expect(result.DESKTOP_SESSION).toBe("gnome");
		expect(result.DESKTOP_STARTUP_ID).toBe("startup-123");
		expect(result.HOME).toBe("/Users/test");
	});

	test("build-tool prefix keys are stripped", () => {
		const result = stripTerminalRuntimeEnv(secretsEnv);
		expect(result.VITE_API_URL).toBeUndefined();
		expect(result.NEXT_PUBLIC_KEY).toBeUndefined();
		expect(result.TURBO_TEAM).toBeUndefined();
	});

	test("removed legacy vars do not reach PTY env", () => {
		const result = stripTerminalRuntimeEnv(secretsEnv);
		expect(result.ORGANON_PANE_ID).toBeUndefined();
		expect(result.ORGANON_TAB_ID).toBeUndefined();
		expect(result.ORGANON_PORT).toBeUndefined();
		expect(result.ORGANON_HOOK_VERSION).toBeUndefined();
		expect(result.ORGANON_WORKSPACE_NAME).toBeUndefined();
	});

	test("user shell env vars survive stripping", () => {
		const result = stripTerminalRuntimeEnv(secretsEnv);
		expect(result.HOME).toBe("/Users/test");
		expect(result.PATH).toBe("/usr/bin:/usr/local/bin");
		expect(result.SHELL).toBe("/bin/zsh");
		expect(result.EDITOR).toBe("vim");
	});

	test("explicit Organon support keys are kept", () => {
		const result = stripTerminalRuntimeEnv(secretsEnv);
		expect(result.ORGANON_HOME_DIR).toBe("/Users/test/.organon");
	});

	test("shell-derived env preserves user tooling vars", () => {
		const shellEnv: Record<string, string> = {
			HOME: "/Users/dev",
			PATH: "/opt/homebrew/bin:/usr/local/bin:/usr/bin",
			SHELL: "/bin/zsh",
			NVM_DIR: "/Users/dev/.nvm",
			PYENV_ROOT: "/Users/dev/.pyenv",
			GOPATH: "/Users/dev/go",
			SSH_AUTH_SOCK: "/tmp/ssh-agent.sock",
		};
		const result = stripTerminalRuntimeEnv(shellEnv);
		expect(result.NVM_DIR).toBe("/Users/dev/.nvm");
		expect(result.PYENV_ROOT).toBe("/Users/dev/.pyenv");
		expect(result.GOPATH).toBe("/Users/dev/go");
		expect(result.SSH_AUTH_SOCK).toBe("/tmp/ssh-agent.sock");
	});
});

// ── Shell launch behavior ────────────────────────────────────────────

describe("getShellLaunchArgs", () => {
	const organonHomeDir = "/tmp/test-organon";

	test("zsh launches as login shell", () => {
		expect(getShellLaunchArgs({ shell: "/bin/zsh", organonHomeDir })).toEqual([
			"-l",
		]);
	});

	test("bash falls back to login shell when rcfile missing", () => {
		const args = getShellLaunchArgs({ shell: "/bin/bash", organonHomeDir });
		expect(args).toEqual(["-l"]);
	});

	test("fish uses init-command", () => {
		const args = getShellLaunchArgs({
			shell: "/usr/bin/fish",
			organonHomeDir,
		});
		expect(args[0]).toBe("-l");
		expect(args[1]).toBe("--init-command");
		expect(args[2]).toContain("_organon_bin");
		expect(args[2]).toContain("133;A");
	});

	test("sh launches as login shell", () => {
		expect(getShellLaunchArgs({ shell: "/bin/sh", organonHomeDir })).toEqual([
			"-l",
		]);
	});

	test("ksh launches as login shell", () => {
		expect(
			getShellLaunchArgs({ shell: "/usr/bin/ksh", organonHomeDir }),
		).toEqual(["-l"]);
	});

	test("unsupported shells launch natively without bootstrap", () => {
		expect(
			getShellLaunchArgs({ shell: "/usr/bin/pwsh", organonHomeDir }),
		).toEqual([]);
	});
});

describe("shellLaunchExpectsReadyMarker", () => {
	test("recognizes current zsh and bash wrappers", () => {
		const organonHomeDir = mkdtempSync(
			path.join(tmpdir(), "organon-shell-ready-"),
		);
		try {
			mkdirSync(path.join(organonHomeDir, "zsh"), { recursive: true });
			mkdirSync(path.join(organonHomeDir, "bash"), { recursive: true });
			writeFileSync(path.join(organonHomeDir, "zsh", ".zshrc"), "# rc\n");
			writeFileSync(
				path.join(organonHomeDir, "zsh", ".zlogin"),
				'printf "\\033]133;A\\007"\n',
			);
			writeFileSync(
				path.join(organonHomeDir, "bash", "rcfile"),
				'printf "\\033]133;A\\007"\n',
			);

			expect(
				shellLaunchExpectsReadyMarker({
					shell: "/bin/zsh",
					organonHomeDir,
				}),
			).toBe(true);
			expect(
				shellLaunchExpectsReadyMarker({
					shell: "/bin/bash",
					organonHomeDir,
				}),
			).toBe(true);
		} finally {
			rmSync(organonHomeDir, { recursive: true, force: true });
		}
	});

	test("does not trust stale or incomplete wrapper files", () => {
		const organonHomeDir = mkdtempSync(
			path.join(tmpdir(), "organon-shell-stale-"),
		);
		try {
			mkdirSync(path.join(organonHomeDir, "zsh"), { recursive: true });
			mkdirSync(path.join(organonHomeDir, "bash"), { recursive: true });
			writeFileSync(path.join(organonHomeDir, "zsh", ".zshrc"), "# rc\n");
			writeFileSync(
				path.join(organonHomeDir, "zsh", ".zlogin"),
				"# stale wrapper\n",
			);
			writeFileSync(
				path.join(organonHomeDir, "bash", "rcfile"),
				"# stale wrapper\n",
			);

			expect(
				shellLaunchExpectsReadyMarker({
					shell: "/bin/zsh",
					organonHomeDir,
				}),
			).toBe(false);
			expect(
				shellLaunchExpectsReadyMarker({
					shell: "/bin/bash",
					organonHomeDir,
				}),
			).toBe(false);
		} finally {
			rmSync(organonHomeDir, { recursive: true, force: true });
		}
	});

	test("recognizes fish's injected marker without wrapper files", () => {
		expect(
			shellLaunchExpectsReadyMarker({
				shell: "/usr/bin/fish",
				organonHomeDir: "/tmp/missing-organon-home",
			}),
		).toBe(true);
	});
});

describe("getShellBootstrapEnv", () => {
	test("zsh bootstrap applies only when wrapper files exist", () => {
		const result = getShellBootstrapEnv({
			shell: "/bin/zsh",
			baseEnv: { HOME: "/Users/test" },
			organonHomeDir: "/tmp/nonexistent-organon-dir",
		});
		expect(result).toEqual({});
	});

	test("bash returns no bootstrap env keys", () => {
		const result = getShellBootstrapEnv({
			shell: "/bin/bash",
			baseEnv: {},
			organonHomeDir: "/tmp/test",
		});
		expect(result).toEqual({});
	});

	test("fish returns no bootstrap env keys", () => {
		const result = getShellBootstrapEnv({
			shell: "/usr/bin/fish",
			baseEnv: {},
			organonHomeDir: "/tmp/test",
		});
		expect(result).toEqual({});
	});

	test("unsupported shells return no bootstrap env", () => {
		const result = getShellBootstrapEnv({
			shell: "/usr/bin/pwsh",
			baseEnv: {},
			organonHomeDir: "/tmp/test",
		});
		expect(result).toEqual({});
	});
});

// ── Terminal base env preservation ───────────────────────────────────

describe("terminal base env preservation", () => {
	test("getTerminalBaseEnv throws when not initialized", () => {
		resetTerminalBaseEnvForTests();
		expect(() => getTerminalBaseEnv()).toThrow("not initialized");
	});

	test("PTY env is built from preserved snapshot, not live process.env", () => {
		resetTerminalBaseEnvForTests();

		// Simulate host-service startup: process.env = shellSnapshot + runtime keys
		const originalProcessEnv = { ...process.env };
		try {
			// Set up process.env as if desktop spawned host-service
			process.env.HOME = "/Users/test";
			process.env.PATH = "/usr/bin";
			process.env.SHELL = "/bin/zsh";
			process.env.NVM_DIR = "/Users/test/.nvm";
			// Runtime keys that should be stripped
			process.env.HOST_SERVICE_SECRET = "secret-123";
			process.env.ORGANIZATION_ID = "org-abc";
			process.env.ELECTRON_RUN_AS_NODE = "1";

			initTerminalBaseEnv();

			const baseEnv = getTerminalBaseEnv();

			// Shell vars preserved
			expect(baseEnv.HOME).toBe("/Users/test");
			expect(baseEnv.PATH).toBe("/usr/bin");
			expect(baseEnv.SHELL).toBe("/bin/zsh");
			expect(baseEnv.NVM_DIR).toBe("/Users/test/.nvm");

			// Runtime keys stripped
			expect(baseEnv.HOST_SERVICE_SECRET).toBeUndefined();
			expect(baseEnv.ORGANIZATION_ID).toBeUndefined();
			expect(baseEnv.ELECTRON_RUN_AS_NODE).toBeUndefined();

			// Modify process.env after init — preserved snapshot unaffected
			process.env.INJECTED_LATER = "should-not-appear";
			const freshBaseEnv = getTerminalBaseEnv();
			expect(freshBaseEnv.INJECTED_LATER).toBeUndefined();
		} finally {
			// Restore original process.env
			for (const key of Object.keys(process.env)) {
				if (!(key in originalProcessEnv)) {
					delete process.env[key];
				}
			}
			for (const [key, value] of Object.entries(originalProcessEnv)) {
				process.env[key] = value;
			}
			resetTerminalBaseEnvForTests();
		}
	});

	test("shell resolution failure means no terminal base env", () => {
		resetTerminalBaseEnvForTests();
		// Without calling initTerminalBaseEnv(), getTerminalBaseEnv throws
		expect(() => getTerminalBaseEnv()).toThrow();
	});
});

describe("terminal base env recovery", () => {
	const SHELL_PATH = "/Users/test/.nvm/versions/node/v22/bin:/usr/bin";

	test("a failed shell snapshot is tried again until the shell answers", async () => {
		resetTerminalBaseEnvForTests();
		const originalPath = process.env.PATH;
		process.env.PATH = "/usr/bin:/bin";
		let attempts = 0;
		const waits: number[] = [];
		try {
			await initTerminalBaseEnvFromShell({
				resolveShellEnv: async () => {
					attempts++;
					if (attempts < 3) {
						throw new Error("Shell env resolution timed out after 8000ms");
					}
					return { PATH: SHELL_PATH, HOME: "/Users/test" };
				},
				retryDelaysMs: [10, 20],
				sleep: async (ms) => {
					waits.push(ms);
				},
			});
			expect(getTerminalBaseEnv().PATH).not.toContain(".nvm");

			await terminalBaseEnvRecoveryForTests();

			expect(attempts).toBe(3);
			expect(waits).toEqual([10, 20]);
			expect(getTerminalBaseEnv().PATH).toBe(SHELL_PATH);
		} finally {
			process.env.PATH = originalPath;
			resetTerminalBaseEnvForTests();
		}
	});

	test("retries stop after the last delay", async () => {
		resetTerminalBaseEnvForTests();
		let attempts = 0;
		try {
			await initTerminalBaseEnvFromShell({
				resolveShellEnv: async () => {
					attempts++;
					throw new Error("Shell env resolution timed out after 8000ms");
				},
				retryDelaysMs: [10, 20],
				sleep: async () => {},
			});
			await terminalBaseEnvRecoveryForTests();

			expect(attempts).toBe(3);
		} finally {
			resetTerminalBaseEnvForTests();
		}
	});

	test("an env set directly is not replaced by a pending retry", async () => {
		resetTerminalBaseEnvForTests();
		let attempts = 0;
		let wake = () => {};
		try {
			await initTerminalBaseEnvFromShell({
				resolveShellEnv: async () => {
					attempts++;
					if (attempts === 1) throw new Error("timed out");
					return { PATH: SHELL_PATH };
				},
				retryDelaysMs: [10],
				sleep: () =>
					new Promise<void>((resolve) => {
						wake = resolve;
					}),
			});
			initTerminalBaseEnv({ PATH: "/direct" });
			wake();
			await terminalBaseEnvRecoveryForTests();

			expect(getTerminalBaseEnv().PATH).toBe("/direct");
		} finally {
			resetTerminalBaseEnvForTests();
		}
	});

	test("a shell snapshot that succeeds first time is not tried again", async () => {
		resetTerminalBaseEnvForTests();
		let attempts = 0;
		try {
			await initTerminalBaseEnvFromShell({
				resolveShellEnv: async () => {
					attempts++;
					return { PATH: SHELL_PATH };
				},
				sleep: async () => {},
			});
			await terminalBaseEnvRecoveryForTests();

			expect(attempts).toBe(1);
			expect(getTerminalBaseEnv().PATH).toBe(SHELL_PATH);
		} finally {
			resetTerminalBaseEnvForTests();
		}
	});
});

// ── buildV2TerminalEnv ───────────────────────────────────────────────

describe("buildV2TerminalEnv", () => {
	const baseParams = {
		baseEnv: {
			HOME: "/Users/test",
			PATH: "/usr/bin",
			SHELL: "/bin/zsh",
			ORGANON_HOME_DIR: "/Users/test/.organon",
		},
		shell: "/bin/zsh",
		organonHomeDir: "/Users/test/.organon",
		organizationId: "org-1",
		cwd: "/tmp/workspace",
		terminalId: "term-1",
		workspaceId: "ws-1",
		workspacePath: "/tmp/workspace",
		rootPath: "/tmp/repo",
		organonEnv: "production" as const,
	};

	test("injects the public terminal contract and retained v2 metadata", () => {
		const env = buildV2TerminalEnv(baseParams);
		expect(env).toMatchObject({
			TERM: "xterm-256color",
			COLORTERM: "truecolor",
			PWD: "/tmp/workspace",
			ORGANON_TERMINAL_ID: "term-1",
			ORGANON_ORGANIZATION_ID: "org-1",
			ORGANON_WORKSPACE_ID: "ws-1",
			ORGANON_WORKSPACE_PATH: "/tmp/workspace",
			ORGANON_ROOT_PATH: "/tmp/repo",
			ORGANON_ENV: "production",
		});
		expect(env.SHELL).toBe("/bin/zsh");
		expect(env.LANG).toContain("UTF-8");
	});

	test("claims no terminal identity, even one inherited from the parent", () => {
		const env = buildV2TerminalEnv({
			...baseParams,
			baseEnv: {
				...baseParams.baseEnv,
				TERM_PROGRAM: "vscode",
				TERM_PROGRAM_VERSION: "1.105.0",
			},
		});
		expect(env.TERM_PROGRAM).toBeUndefined();
		expect(env.TERM_PROGRAM_VERSION).toBeUndefined();
	});

	test("sets SHELL to the selected launch shell even when base env was stale", () => {
		const env = buildV2TerminalEnv({
			...baseParams,
			baseEnv: { ...baseParams.baseEnv, SHELL: "/bin/bash" },
			shell: "/opt/homebrew/bin/fish",
		});
		expect(env.SHELL).toBe("/opt/homebrew/bin/fish");
	});

	test("allows empty root path and alternate Organon env without breaking the contract", () => {
		const env = buildV2TerminalEnv({ ...baseParams, rootPath: "" });
		expect(env.ORGANON_ROOT_PATH).toBe("");

		const devEnv = buildV2TerminalEnv({
			...baseParams,
			rootPath: "",
			organonEnv: "development",
		});
		expect(devEnv.ORGANON_ENV).toBe("development");
		expect(devEnv.ORGANON_ROOT_PATH).toBe("");
	});

	test("defaults COLORFGBG to dark mode", () => {
		const env = buildV2TerminalEnv(baseParams);
		expect(env.COLORFGBG).toBe("15;0");
	});

	test("sets COLORFGBG to light mode when themeType is light", () => {
		const env = buildV2TerminalEnv({
			...baseParams,
			themeType: "light",
		});
		expect(env.COLORFGBG).toBe("0;15");
	});

	test("defaults TERM_THEME to dark", () => {
		const env = buildV2TerminalEnv(baseParams);
		expect(env.TERM_THEME).toBe("dark");
	});

	test("sets TERM_THEME to dark when themeType is dark", () => {
		const env = buildV2TerminalEnv({
			...baseParams,
			themeType: "dark",
		});
		expect(env.TERM_THEME).toBe("dark");
	});

	test("sets TERM_THEME to light when themeType is light", () => {
		const env = buildV2TerminalEnv({
			...baseParams,
			themeType: "light",
		});
		expect(env.TERM_THEME).toBe("light");
	});

	test("drops removed v1 metadata while preserving user shell vars", () => {
		const env = buildV2TerminalEnv({
			...baseParams,
			baseEnv: {
				...baseParams.baseEnv,
				ORGANON_PANE_ID: "pane-1",
				ORGANON_TAB_ID: "tab-1",
				ORGANON_PORT: "51741",
				ORGANON_HOOK_VERSION: "2",
				ORGANON_WORKSPACE_NAME: "my-workspace",
				NVM_DIR: "/Users/test/.nvm",
				SSH_AUTH_SOCK: "/tmp/ssh.sock",
			},
		});
		expect(env.ORGANON_PANE_ID).toBeUndefined();
		expect(env.ORGANON_TAB_ID).toBeUndefined();
		expect(env.ORGANON_PORT).toBeUndefined();
		expect(env.ORGANON_HOOK_VERSION).toBeUndefined();
		expect(env.ORGANON_WORKSPACE_NAME).toBeUndefined();
		expect(env.NVM_DIR).toBe("/Users/test/.nvm");
		expect(env.SSH_AUTH_SOCK).toBe("/tmp/ssh.sock");
	});
});

// ── Integration: env never degenerates to process.env ────────────────

describe("v2 env contract boundary", () => {
	test("runtime secrets in base env are stripped even when present", () => {
		// Simulate a base env that somehow has runtime secrets
		// (e.g. from shell snapshot contamination)
		const env = buildV2TerminalEnv({
			baseEnv: {
				HOME: "/Users/test",
				PATH: "/usr/bin",
				SHELL: "/bin/zsh",
				HOST_SERVICE_SECRET: "top-secret",
				AUTH_TOKEN: "bearer-xyz",
				ORGANIZATION_ID: "org-abc",
				NODE_ENV: "production",
				VITE_SECRET: "vite-key",
				npm_package_name: "organon",
				ELECTRON_IS_DEV: "1",
			},
			shell: "/bin/zsh",
			organonHomeDir: "/Users/test/.organon",
			organizationId: "org-abc",
			cwd: "/tmp/ws",
			terminalId: "t-1",
			workspaceId: "w-1",
			workspacePath: "/tmp/ws",
			rootPath: "",
			organonEnv: "production",
		});

		// None of the runtime secrets should be present
		expect(env.HOST_SERVICE_SECRET).toBeUndefined();
		expect(env.AUTH_TOKEN).toBeUndefined();
		expect(env.ORGANIZATION_ID).toBeUndefined();
		expect(env.ORGANON_ORGANIZATION_ID).toBe("org-abc");
		expect(env.NODE_ENV).toBeUndefined();
		expect(env.VITE_SECRET).toBeUndefined();
		expect(env.npm_package_name).toBeUndefined();
		expect(env.ELECTRON_IS_DEV).toBeUndefined();

		// But user shell vars remain
		expect(env.HOME).toBe("/Users/test");
		expect(env.PATH).toBe("/usr/bin");
		expect(env.SHELL).toBe("/bin/zsh");
	});
});
