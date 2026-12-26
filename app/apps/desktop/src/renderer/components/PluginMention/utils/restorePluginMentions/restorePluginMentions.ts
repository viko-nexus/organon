import type { Editor } from "@tiptap/core";
import { PLUGIN_MENTION_NODE_NAME } from "../../PluginMentionNode";
import type { PluginMentionOption } from "../../types";
import { findPluginMentions } from "../findPluginMentions";

interface Replacement {
	from: number;
	to: number;
	attrs: { name: string; label: string };
}

/**
 * Swaps bare `@name` text that was read before the catalog loaded for chips.
 * Each swap replaces exactly that range, so nothing else moves.
 */
export function restorePluginMentions(
	editor: Editor,
	resolvePlugin: (name: string) => PluginMentionOption | null,
): boolean {
	const type = editor.schema.nodes[PLUGIN_MENTION_NODE_NAME];
	if (!type) return false;
	const replacements: Replacement[] = [];

	editor.state.doc.descendants((node, pos) => {
		if (node.type.spec.code) return false;
		if (!node.isText || !node.text) return;
		if (node.marks.some((mark) => mark.type.name === "code")) return;
		for (const match of findPluginMentions(node.text, resolvePlugin)) {
			replacements.push({
				from: pos + match.start,
				to: pos + match.end,
				attrs: { name: match.plugin.name, label: match.plugin.displayName },
			});
		}
	});

	if (replacements.length === 0) return false;
	const tr = editor.state.tr;
	for (const replacement of replacements.reverse()) {
		tr.replaceWith(
			replacement.from,
			replacement.to,
			type.create(replacement.attrs),
		);
	}
	editor.view.dispatch(tr);
	return true;
}
