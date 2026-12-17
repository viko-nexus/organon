---
name: skill-creator
description: Create or revise a reusable skill in the Organon skill library. Use when the user asks to save a workflow as a skill, make a skill, or change one of their own skills, including "make a skill out of this", "turn this into a skill", "update my release-notes skill". Not for ordinary one-off tasks, and not for installing plugins (use organon:plugins).
license: PolyForm-Noncommercial-1.0.0 (see NOTICE)
allowed-tools: Bash(organon:*)
---

# Create a skill in the library

Clarify the skill's purpose and when it should apply from the user's request. Ask only for missing information that changes the result. Keep the instructions focused on knowledge or decisions the agent would otherwise miss.

1. Run `organon skills library list` to check for an existing skill. For a revision, run `organon skills library read --name NAME` and keep its `revision`. Its `path` is the saved folder: copy it to a working folder, never edit the library itself.
2. Prepare the working folder outside the project, for example under `mktemp -d`. Do not edit the copies in `~/.organon/agents/` to publish a revision.
3. Write `SKILL.md` with YAML frontmatter that has `name` (lowercase letters, digits and single hyphens, up to 64 characters) and `description` (up to 500 characters). The description says what the skill does and when to use it. Put quotes around a value with a colon. A revision keeps the name.
4. Write concise Markdown instructions: intended outcome, useful workflow, constraints specific to the task, and how to verify success. Preserve user intent. Creating a skill does not authorize publishing, sending messages, or other external actions.
5. Add `scripts/`, `references/` or `assets/` only when needed. Link references from `SKILL.md` and explain when to read them. Do not include secrets, environment files, dependencies, symlinks or archives. A skill has at most 200 files and 10 MB.
6. Check the instructions against a representative request. Inspect scripts for safety and test them only within the user's authorized scope. Saving does not run scripts.
7. Save it, and report the name and revision the command answers with.

```bash
organon skills library save --path FOLDER              # a new skill
organon skills library save --path FOLDER --revise 2   # the revision after 2
```

Saving a new skill also gives it to the agent this chat runs as. Other agents must get it explicitly. Saving a revision keeps the earlier ones and updates only this agent, if it has the skill. A running chat keeps the skills it started with.

Give another agent a skill, or another revision, only when the user asks:

```bash
organon skills library add --name NAME --revision 2 --agent AGENT_ID
```

If a revision conflict occurs, read the latest revision and reconcile the changes before you save again. If the skill was saved but the agent did not get it, run the `add` command that the error names; do not save it twice. A skill that was changed by hand, or did not come from the library, is never replaced by these commands: tell the user to do it in Settings, Agents, Skills.
