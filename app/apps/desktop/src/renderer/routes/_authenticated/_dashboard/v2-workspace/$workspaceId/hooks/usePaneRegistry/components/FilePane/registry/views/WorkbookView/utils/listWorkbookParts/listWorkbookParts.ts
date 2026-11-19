import { CFB } from "xlsx";

export interface WorkbookParts {
	paths: string[];
	readText: (path: string) => string;
}

const FILE_ENTRY = 2;

/** Lists the parts inside an xlsx package without parsing the workbook. */
export function listWorkbookParts(bytes: Uint8Array): WorkbookParts {
	const container = CFB.read(bytes, { type: "array" });
	const files = new Map<string, Uint8Array>();
	container.FullPaths.forEach((fullPath: string, index: number) => {
		const entry = container.FileIndex[index];
		if (entry?.type !== FILE_ENTRY) return;
		const path = fullPath.replace(/^Root Entry\//, "").replace(/^\/+/, "");
		files.set(path, (entry.content ?? new Uint8Array()) as Uint8Array);
	});
	const decoder = new TextDecoder();
	return {
		paths: [...files.keys()],
		readText: (path) => {
			const content = files.get(path);
			return content ? decoder.decode(content) : "";
		},
	};
}
