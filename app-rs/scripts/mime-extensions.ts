// Writes the media type to extension table the attachment store names files with
// (`mimeTypes.extension`, attachments/storage.ts), from the mime-types host-service resolves.
//
//   bun --no-install run app-rs/scripts/mime-extensions.ts <app-dir> <out.json>
//
// <app-dir> is an `app/` folder with node_modules (the main checkout's). Run it again when
// host-service's mime-types or mime-db version changes.
import { writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join, resolve } from "node:path";

const [appDir, out] = process.argv.slice(2);
if (!appDir || !out) {
	console.error("usage: mime-extensions.ts <app-dir> <out.json>");
	process.exit(1);
}
const require = createRequire(
	join(resolve(appDir), "packages/host-service/package.json"),
);
const mimeTypes = require("mime-types") as {
	extensions: Record<string, string[]>;
	extension: (type: string) => string | false;
};
const version = (name: string) =>
	(require(`${name}/package.json`) as { version: string }).version;
const dbVersion = (
	createRequire(require.resolve("mime-types"))("mime-db/package.json") as {
		version: string;
	}
).version;

const extensions: Record<string, string> = {};
for (const type of Object.keys(mimeTypes.extensions).sort()) {
	const first = mimeTypes.extension(type);
	if (first) extensions[type] = first;
}
// Spot checks of `extension()` itself on inputs the table alone does not show.
const checks = [
	"IMAGE/PNG",
	" image/png ; charset=x",
	"image/png;x",
	"\timage/jpeg",
	"image/png ",
	" image/png",
	"text/plain ",
	"image/",
	"",
	"application/x-unknown",
].map((input) => ({ input, extension: mimeTypes.extension(input) }));
writeFileSync(
	out,
	`${JSON.stringify(
		{
			mimeTypes: version("mime-types"),
			mimeDb: dbVersion,
			extensions,
			checks,
		},
		null,
		1,
	)}\n`,
);
console.log(`${Object.keys(extensions).length} types`);
