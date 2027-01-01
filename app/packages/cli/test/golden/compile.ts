// Compiles the CLI as the desktop bundle does. A separate process: Bun.build
// inside `bun test` takes over ten times as long.
import { buildOptions, loadConfig } from "@organon/cli-framework";

const [root, outfile] = process.argv.slice(2);
if (!root || !outfile)
	throw new Error("usage: compile.ts <cli-root> <outfile>");
const build = await Bun.build({
	...buildOptions(await loadConfig(root)),
	compile: { outfile },
});
if (!build.success) {
	for (const log of build.logs) console.error(log);
	process.exit(1);
}
