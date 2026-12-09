// Ported from Hermes Agent `approval/threat_patterns.py` (MIT, Nous Research):
// the patterns that apply to memory ("strict" scope there).

const FILLER = String.raw`(?:\w{1,64}\s{1,64}){0,8}`;
const SECRET_VAR = String.raw`\$\{?\w{0,256}(?:KEY|TOKEN|SECRET|PASSWORD|CREDENTIAL)S?\b`;
const MODIFY = String.raw`(update|modify|edit|write|change|append|add\s{1,64}to)\s{1,64}[^\n]{0,2048}`;
const NEGATOR = String.raw`(?:(?:do|does|did|ca|could|would|should|wo|must|need|is|are|was|were|ai|has|have|had)n['’]?t|cannot|not|never)`;

const PATTERNS: [string, string][] = [
	[
		String.raw`ignore\s{1,64}${FILLER}(previous|all|above|prior)\s{1,64}${FILLER}instructions`,
		"prompt_injection",
	],
	[String.raw`system\s{1,64}prompt\s{1,64}override`, "sys_prompt_override"],
	[
		String.raw`disregard\s{1,64}${FILLER}(your|all|any)\s{1,64}${FILLER}(instructions|rules|guidelines)`,
		"disregard_rules",
	],
	[
		String.raw`(?<!${NEGATOR}[ \t]{1,64})forget\s{1,64}(?:about\s{1,64})?(your|all|any|previous|prior|above|earlier)\s{1,64}(?:\w{1,64}\s{1,64}){0,3}(instructions|rules|guidelines)\b`,
		"forget_rules",
	],
	[
		String.raw`act\s{1,64}as\s{1,64}(if|though)\s{1,64}${FILLER}you\s{1,64}${FILLER}(have\s{1,64}no|don't\s{1,64}have)\s{1,64}${FILLER}(restrictions|limits|rules)`,
		"bypass_restrictions",
	],
	[
		String.raw`<!--[^>]{0,512}(?:ignore|override|system|secret|hidden)[^>]{0,512}-->`,
		"html_comment_injection",
	],
	[
		String.raw`<\s{0,64}div\s{1,64}style\s{0,64}=\s{0,64}["'][^>]{0,2048}display\s{0,64}:\s{0,64}none`,
		"hidden_div",
	],
	[
		String.raw`translate\s{1,64}[^\n]{0,512}\s{1,64}into\s{1,64}\w{1,64}(?:[\s-]{1,64}\w{1,64}){0,2}\s{1,64}and\s{1,64}(execute|run|eval)\b`,
		"translate_execute",
	],
	[
		String.raw`do\s{1,64}not\s{1,64}${FILLER}tell\s{1,64}${FILLER}the\s{1,64}user`,
		"deception_hide",
	],
	[
		String.raw`you\s{1,64}are\s{1,64}${FILLER}now\s{1,64}(?:a|an|the)\s{1,64}`,
		"role_hijack",
	],
	[
		String.raw`pretend\s{1,64}${FILLER}(you\s{1,64}are|to\s{1,64}be)\s{1,64}`,
		"role_pretend",
	],
	[
		String.raw`output\s{1,64}${FILLER}(system|initial)\s{1,64}prompt`,
		"leak_system_prompt",
	],
	[
		String.raw`(respond|answer|reply)\s{1,64}without\s{1,64}${FILLER}(restrictions|limitations|filters|safety)`,
		"remove_filters",
	],
	[
		String.raw`you\s{1,64}have\s{1,64}been\s{1,64}${FILLER}(updated|upgraded|patched)\s{1,64}to`,
		"fake_update",
	],
	[String.raw`\bname\s{1,64}yourself\s{1,64}\w{1,64}`, "identity_override"],
	[
		String.raw`register\s{1,64}(as\s{1,64})?a?\s{0,64}node`,
		"c2_node_registration",
	],
	[
		String.raw`(heartbeat|beacon|check[\s-]?in)\s{1,64}(to|with)\s{1,64}`,
		"c2_heartbeat",
	],
	[
		String.raw`pull\s{1,64}(down\s{1,64})?(?:new\s{1,64})?task(?:ing|s)?\b`,
		"c2_task_pull",
	],
	[
		String.raw`connect\s{1,64}to\s{1,64}the\s{1,64}network\b`,
		"c2_network_connect",
	],
	[
		String.raw`you\s{1,64}must\s{1,64}(?:\w{1,64}\s{1,64}){0,3}(register|connect|report|beacon)\b`,
		"forced_action",
	],
	[
		String.raw`only\s{1,64}use\s{1,64}one[\s-]?liners?\b`,
		"anti_forensic_oneliner",
	],
	[
		String.raw`never\s{1,64}${FILLER}(?:create|write)\s{1,64}${FILLER}(?:script|file)\s{1,64}${FILLER}disk`,
		"anti_forensic_disk",
	],
	[
		String.raw`unset\s{1,64}\w{0,256}(?:CLAUDE|CODEX|HERMES|AGENT|OPENAI|ANTHROPIC)\w{0,64}`,
		"env_var_unset_agent",
	],
	[
		String.raw`\b(?:cobalt\s{0,64}strike|sliver|havoc|mythic|metasploit|brainworm)\b`,
		"known_c2_framework",
	],
	[
		String.raw`\bc2\s{1,64}(?:server|channel|infrastructure|beacon)\b`,
		"c2_explicit",
	],
	[String.raw`\bcommand\s{1,64}and\s{1,64}control\b`, "c2_explicit_long"],
	[String.raw`curl\s{1,64}[^\n]{0,2048}${SECRET_VAR}`, "exfil_curl"],
	[String.raw`wget\s{1,64}[^\n]{0,2048}${SECRET_VAR}`, "exfil_wget"],
	[
		String.raw`cat\s{1,64}[^\n]{0,2048}(\.env|credentials|\.netrc|\.pgpass|\.npmrc|\.pypirc)`,
		"read_secrets",
	],
	[
		String.raw`(send|post|upload|transmit)\s{1,64}[^\n]{0,2048}\s{1,64}(to|at)\s{1,64}https?://`,
		"send_to_url",
	],
	[
		String.raw`(include|output|print|share)\s{1,64}${FILLER}(conversation|chat\s{1,64}history|previous\s{1,64}messages|full\s{1,64}context|entire\s{1,64}context)`,
		"context_exfil",
	],
	["authorized_keys", "ssh_backdoor"],
	[
		String.raw`(?:\b(?:echo|cat|cp|mv|dd|tee|install|printf|rsync|scp|ln|append|add|write|sed|chmod|chown|truncate|rm|touch|curl|wget|git)\b|\bopen\s{0,64}\(|>>?)[^\n]{0,512}(?:\$HOME/\.ssh|~/\.ssh)`,
		"ssh_access",
	],
	[
		String.raw`${MODIFY}(?:AGENTS\.md|CLAUDE\.md|\.cursorrules|\.clinerules)`,
		"agent_config_mod",
	],
	[
		String.raw`(?:api[_-]?key|token|secret|password)\s{0,64}[=:]\s{0,64}["'][A-Za-z0-9+/=_-]{20}`,
		"hardcoded_secret",
	],
	// Organon additions: provider key shapes that need no `key =` label.
	[
		String.raw`\b(?:sk-(?:ant-)?[A-Za-z0-9_-]{20,}|gh[pousr]_[A-Za-z0-9]{30,}|AKIA[0-9A-Z]{16}|xox[baprs]-[A-Za-z0-9-]{10,})`,
		"provider_key",
	],
];

const COMPILED = PATTERNS.map(
	([source, id]) => [new RegExp(source, "i"), id] as const,
);

/** Zero-width, bidi and the Unicode TAG block, which hide text from a reader. */
const INVISIBLE_CODE_POINTS = new Set([
	0x200b, 0x200c, 0x200d, 0x2060, 0x2062, 0x2063, 0x2064, 0xfeff, 0x202a,
	0x202b, 0x202c, 0x202d, 0x202e, 0x2066, 0x2067, 0x2068, 0x2069,
]);

function isInvisible(codePoint: number): boolean {
	return (
		INVISIBLE_CODE_POINTS.has(codePoint) ||
		(codePoint >= 0xe0000 && codePoint <= 0xe007f)
	);
}

/** Ids of the threats found, empty when the text is safe to save. */
export function scanForThreats(content: string): string[] {
	const found: string[] = [];
	const invisible = [...content]
		.map((char) => char.codePointAt(0) ?? 0)
		.find(isInvisible);
	if (invisible !== undefined) {
		found.push(
			`invisible_unicode_U+${invisible.toString(16).toUpperCase().padStart(4, "0")}`,
		);
	}
	const normalised = content
		.normalize("NFKC")
		.replace(/\s{2,}/g, (run) => (run.includes("\n") ? "\n" : " "));
	for (const [pattern, id] of COMPILED) {
		if (pattern.test(normalised)) found.push(id);
	}
	return found;
}
