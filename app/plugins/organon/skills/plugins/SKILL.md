---
name: plugins
description: Manage the Organon plugins already on this machine - enable, disable or remove one, sync their skills into the directories agents read - and author plugins in a marketplace repo. Use when the user wants a plugin turned on or off, removed, its skills re-synced, or wants to create, validate or publish a plugin.
argument-hint: the plugin, and what you want done with it
allowed-tools: Bash(organon plugins:*) Bash(organon skills:*)
---

# Plugins

A plugin brings **skills**, which land in the directories agents read, and MCP entries that
Claude and Codex read. Everything here works on this machine only: there is no account, catalog
or credential proxy behind it.

## 1. See what is there

```bash
organon skills list                   # skills on this machine, and their paths
```

## 2. Turn things on and off

```bash
organon plugins disable linear       # keep the install, stop provisioning its skills
organon plugins enable linear
organon plugins uninstall linear     # remove it, and reap the skills it provisioned
organon plugins sync                 # converge skill folders and MCP entries with what is installed
```

Add `--marketplace <name>`, or write `name@marketplace`, when two marketplaces carry the same
name. `uninstall` reaps only what the plugin provisioned; hand-written skills in the same
directory are left alone.

These four commands need the Organon desktop app running: the app makes the change, so it stays
the only writer of the agents' config files. If the app is closed, the command fails and says so;
open Organon and run it again. The authoring commands below work without the app.

## 3. Author a plugin

Run these inside a marketplace repo:

```bash
organon plugins create my-plugin         # scaffold it and add it to the marketplace
organon plugins validate                 # check every plugin, or pass a plugin folder
organon plugins publish my-plugin --bump patch
```

`publish` cuts a version: it builds the plugin, records it in the marketplace and the generated
bundle, and names the tag to publish it at.

## Anti-patterns

- Treating `organon plugins sync` as a fix for a tool that fails. Sync converges skills and MCP
  entries on this machine; it does not sign anything in.
