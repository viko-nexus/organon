# Development

Run the dev server without env validation or auth:

```bash
SKIP_ENV_VALIDATION=1 bun run dev
```

This skips environment variable validation and the sign-in screen. Desktop chat also falls back to local-only session bootstrap in this mode, so you can test chat/streaming without the cloud API as long as you have local model credentials configured.

# Building and installing

Organon's signed build and install runbook is [docs/tech/build.md](https://github.com/viko-nexus/organon/blob/9b16019a11b78dd9a6316f02f6b8d92b9afc78af/docs/tech/build.md) at the repository root. macOS is the only target.
