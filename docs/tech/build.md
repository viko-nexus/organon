# Building and installing Organon

Organon is built from this checkout on the Mac that runs it, for our own use only. It is signed
with a local, self-signed certificate when one is in the keychain (see "Code signing" below), else
ad-hoc.

## Clean checkout

```bash
cd app
bun install --frozen-lockfile
bun run --cwd apps/desktop generate:icons
ORGANON_RELEASE_DIR=release-candidate bun run build:organon
# Candidate: apps/desktop/release-candidate/mac-arm64/Organon.app
```

- The script ([app/scripts/build-organon.sh](../../app/scripts/build-organon.sh)) runs
  `bun install`, `compile:app` and `electron-builder --dir`, with production defaults: the dev
  `.env` is ignored (`ORGANON_IGNORE_DOTENV=1`), so the app serves its API on
  `http://127.0.0.1:4890` and keeps its data in `~/.organon`.
- Check memory first: `sysctl vm.swapusage` and `df -h /System/Volumes/Data`. Do not start a build,
  a full `cargo test` or a desktop typecheck with more than 8 GB of swap in use or less than 15 GB
  of disk free, and stop any test app before it. A model loaded in LM Studio takes about 5 GB
  alone. On 2026-12-16 one was loaded at 19:00:54, while a `cargo test` and a test app ran and
  13 GB of swap was in use. The swap of this 16 GB Mac ran out; macOS suspended Organon, the
  browser and VS Code at 19:01 ("suspending Organon due to swap exhaustion" in the kernel log)
  and the Mac had to be restarted.
- The script refuses to replace a running bundle. Before quitting or installing, follow the
  [installation gate](#installation-gate). The terminal daemon can outlive the window;
  `--install` stops it only if it holds no terminals and refuses to proceed otherwise.
- `--install` rebuilds, replaces the installed app, and removes the build copy. It does not install
  an already verified candidate or make a rollback copy. Do not use it for the gated rollout below.
- Use a separate `ORGANON_RELEASE_DIR` to build while the installed app runs. The build replaces
  that output directory, so do not reuse a directory containing a candidate you still need.
- `compile:app` also builds the Rust host (`organon-next-host`, D-60) from `app-rs/` in
  release mode, with two jobs, and ships it in `Resources/resources/bin`
  ([scripts/build-next-host.ts](../../app/apps/desktop/scripts/build-next-host.ts)). It is the
  app's only host since phase 13 R5: the build stops without `cargo` (or `CARGO`) or a Cargo
  workspace, and on any target but macOS. The bundle has no `host-service.js`, and
  `~/.organon/next-front-door-off` and `next-terminals-off` are no longer read; the undo for a bad
  build is the previous bundle. A packaged app without the binary shows "Organon could not start
  its host" and does not retry.
- The host database's migrations live in `app-rs/crates/host/host-migrations` since phase 13 R6,
  beside `chat-migrations`; the app ships them at `resources/host-migrations` and the dev app reads
  them in place. `bun run generate` in `app/packages/host-service` (drizzle-kit) writes new ones
  there.
- Chats always run in the Rust host (phase 20 step 7-r8). `~/.organon/rust-chat-on`
  ([D-102](../product/decisions.md#d-102--2026-12-16--rust-chats-go-live-per-agent-behind-a-file))
  is no longer read; it stays on disk only for a rollback to an older build.
- Your projects, workspaces and settings live in `~/.organon` and survive a rebuild. On first start
  after a build, new local database migrations run by themselves.

## CLI bundle check

The [CLI bundle workflow](../../.github/workflows/cli-bundle.yml) compiles and runs the CLI from a
locked checkout on a GitHub-hosted Linux runner. It does not sign or install the Mac app.
If hosted runner quota blocks it, run the equivalent check from `app/` in a clean checkout:

```bash
bun install --frozen-lockfile --ignore-scripts
bun run --filter=@organon/i18n build
bun run --cwd apps/desktop bundle:cli
apps/desktop/dist/resources/bin/organon --version
```

Ink imports its optional DevTools peer during compilation. The CLI lists it as a locked build
input so it does not depend on a package left by a previous install.

## Standalone CLI dist

`bun run build:dist --target=<target>` in `app/packages/cli`
([build-dist.ts](../../app/packages/cli/scripts/build-dist.ts)) makes the tarball that
`organon start` runs from without the desktop (D-130). It ships the Rust host for its target as
`bin/organon-host`, built first by the desktop's `build-next-host.ts` (a release build, so check
swap and disk as for any build), with Node only for the Claude ACP translator; the host runs the
pty daemon itself as `organon-host pty-daemon` (phase 28).
The Rust host builds for macOS only: `linux-x64` and `linux-arm64` stop with "no Rust host for
<target>", and `darwin-x64` needs the `x86_64-apple-darwin` Rust target installed.
`scripts/smoke-test.sh <dist-dir> <target>` boots the extracted host as `organon start` does and
checks that it migrates both databases.

## Installation gate

1. Build a separate candidate from the merged revision. Verify the local signature, record hashes
   of `app.asar` and the bundled Rust host when present, and run the [privacy scan](#no-build-machine-paths-in-the-app)
   on the candidate. Do not install a candidate that fails these checks.
2. Before quitting the installed app, confirm authorization, owner presence, idle chats, and no
   terminals that installation would interrupt. Preserve the current bundle as a rollback copy
   outside the directory being replaced. If any gate cannot be verified, defer installation.
3. Quit Organon normally, confirm it and its idle terminal daemon have stopped, then copy the
   verified candidate to `/Applications/Organon.app` and reopen it. Do not rebuild during this step.
4. After installation, verify the signature and compare installed hashes with the candidate. Check
   the local desktop API and host. Run the affected UI or CLI journey when the phase requires it.
   If installation verification fails, restore the previous bundle and verify it. Record what
   passed, what was not checked, and where the rollback bundle is kept in the phase notes.
5. Free disk space ([D-103](../product/decisions.md#d-103--2026-12-16--every-change-ends-with-docs-cleanup-and-an-install)):
   keep only the newest rollback bundle in `~/.organon/install-*`, with every log and script, and
   delete the candidate's source checkout.

## No build-machine paths in the app

A build must not carry this Mac's home folder or user name to another machine.

- Native modules ship without node-gyp's build files (Makefiles, `.mk`, `config.gypi`,
  `gyp-mac-tool`, object files), set in
  [runtime-dependencies.ts](../../app/apps/desktop/runtime-dependencies.ts).
- After packing and before signing, every Mach-O file in `app.asar.unpacked` is stripped of
  debug symbols (`strip -S`), whose debug map names source and object files by absolute path
  ([scripts/strip-native-debug-info.ts](../../app/apps/desktop/scripts/strip-native-debug-info.ts)).
- The bundled CLI names its generated commands module `commands/index.ts`, not its absolute path.
- Check a build outside the repo, where no ignore rules apply:
  `grep -r -a -l "$HOME" /Applications/Organon.app` must print nothing. Inside the repo, `rg`
  skips git-ignored folders, so use `rg -uuu` or `grep`.

## Code signing

Organon keeps secrets such as mail passwords encrypted with Electron's `safeStorage`, whose key is
the "Organon Safe Storage" item in the login keychain. The keychain recognises an app by its
designated requirement. An ad-hoc signature "identifies exactly and only the one program being
signed" ([Apple](https://developer.apple.com/library/archive/documentation/Security/Conceptual/CodeSigningGuide/RequirementLang/RequirementLang.html)),
so every new build looked like another app and macOS asked for the keychain password after each
install.

- The build signs with the "Organon Local Signing" certificate from the login keychain, through
  the custom `mac.sign` hook in
  [scripts/local-signing.ts](../../app/apps/desktop/scripts/local-signing.ts). Every build then has
  the same requirement, `identifier "com.vikonexus.organon" and certificate leaf = H"…"`, so one
  "Always Allow" lasts across builds. Self-signed identities "work by default" for the keychain
  ([Apple](https://developer.apple.com/library/archive/documentation/Security/Conceptual/CodeSigningGuide/AboutCS/AboutCS.html)).
- The certificate is not marked as trusted. electron-builder only looks up trusted identities, so
  the hook passes the certificate's SHA-1 to `@electron/osx-sign` with identity validation off.
  The entitlements for each file still come from electron-builder.
- Without the certificate the build falls back to ad-hoc, as before, and logs it.
- Signing skips Apple's timestamp server (`timestamp: "none"` in each file's options, since
  `@electron/osx-sign` ignores a top-level `timestamp`): local builds are not notarized,
  and on 2026-12-24 three builds in a row failed when one of hundreds of timestamp requests got
  no answer ("A timestamp was expected but was not found"). The certificate is valid until 2036.
- Check a build: `codesign -d -r- Organon.app` must show `certificate leaf`, and
  `codesign --verify --deep --strict Organon.app` must pass.
- The certificate was made on 2026-11-21 and is valid until 2036-11-18. It is a 2048-bit RSA
  self-signed certificate with the code signing extended key usage, imported with access for
  `/usr/bin/codesign` only. To make it again: create the key and certificate with `openssl req -x509`
  (`extendedKeyUsage = critical, codeSigning`), bundle them with `openssl pkcs12 -export`, run
  `security import … -T /usr/bin/codesign` into the login keychain, and delete the key file. A new
  certificate changes the requirement once, so macOS asks one more time.
- It is not trusted by Gatekeeper, so it is not for sharing builds with anyone else.
