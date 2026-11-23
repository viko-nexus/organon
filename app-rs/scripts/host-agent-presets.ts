// The bundled agent presets for app-rs/crates/host/src/procedures/agent_configs.rs, written by
// the TypeScript original (app/packages/shared/src/host-agent-presets.ts), and how
// `JSON.stringify` writes the values that code stores. Run from the repository root:
//
//   bun run app-rs/scripts/host-agent-presets.ts [out.json]
//
// The default output is app-rs/crates/host/src/procedures/host_agent_presets.json. Run it again
// whenever builtin-terminal-agents.ts or host-agent-presets.ts changes.

import { writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
	getDefaultSeedPresets,
	HOST_AGENT_PRESETS,
} from "../../app/packages/shared/src/host-agent-presets";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const out =
	process.argv[2] ??
	path.join(root, "app-rs/crates/host/src/procedures/host_agent_presets.json");

const strings = [
	"",
	"plain",
	"\u0000\u0007\b\t\n\u000b\f\r\u001f\u007f",
	'"quote" \\back/slash',
	"é 😀 \u2028\u2029 \ufeff",
];
// Keys in the order they arrive; JavaScript puts array-index keys first.
const objects: Array<Array<[string, string]>> = [
	[
		["b", "x"],
		["1", "y"],
		["0", "z"],
		["01", "w"],
		["4294967295", "v"],
		["4294967294", "u"],
	],
	[
		["", "empty"],
		[" ", "space"],
		["-1", "minus"],
		["1.5", "dot"],
		["7", "seven"],
	],
];

const presets = HOST_AGENT_PRESETS.map((preset) => ({ ...preset }));
const data = {
	presets,
	defaultSeedIds: getDefaultSeedPresets().map((preset) => preset.presetId),
	stringify: [
		...strings.map((value) => ({ value, json: JSON.stringify([value]) })),
		...objects.map((entries) => ({
			entries,
			json: JSON.stringify(Object.fromEntries(entries)),
		})),
	],
};
writeFileSync(out, `${JSON.stringify(data, null, "\t")}\n`);
console.log(`${presets.length} presets, ${data.defaultSeedIds.length} seeded, to ${out}`);
