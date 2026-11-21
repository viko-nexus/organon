import { useLingui } from "@lingui/react/macro";
import { cn } from "@organon/ui/utils";
import { Blockquote } from "@tiptap/extension-blockquote";
import { Bold } from "@tiptap/extension-bold";
import { BulletList } from "@tiptap/extension-bullet-list";
import { Document } from "@tiptap/extension-document";
import { HardBreak } from "@tiptap/extension-hard-break";
import { History } from "@tiptap/extension-history";
import { Italic } from "@tiptap/extension-italic";
import { Link } from "@tiptap/extension-link";
import { ListItem } from "@tiptap/extension-list-item";
import { OrderedList } from "@tiptap/extension-ordered-list";
import { Paragraph } from "@tiptap/extension-paragraph";
import Placeholder from "@tiptap/extension-placeholder";
import { Strike } from "@tiptap/extension-strike";
import { Text } from "@tiptap/extension-text";
import { Color, TextStyle } from "@tiptap/extension-text-style";
import { Underline } from "@tiptap/extension-underline";
import { type Editor, EditorContent, useEditor } from "@tiptap/react";
import { MailEditorToolbar } from "./components/MailEditorToolbar";

/** Rich text for email: only marks and blocks every mail client shows. */
export function MailEditor({
	initialHtml,
	autoFocus,
	onChange,
	onReady,
	className,
}: {
	initialHtml: string;
	autoFocus: boolean;
	onChange: (value: { html: string; text: string }) => void;
	onReady?: (editor: Editor) => void;
	className?: string;
}) {
	const { t } = useLingui();
	const editor = useEditor({
		autofocus: autoFocus ? "start" : false,
		content: initialHtml,
		extensions: [
			Document,
			Text,
			Paragraph,
			HardBreak,
			History,
			Bold,
			Italic,
			Underline,
			Strike,
			BulletList,
			OrderedList,
			ListItem,
			Blockquote,
			TextStyle,
			Color,
			Link.configure({
				openOnClick: false,
				autolink: true,
				defaultProtocol: "https",
			}),
			Placeholder.configure({
				placeholder: t({ message: "Write your message" }),
			}),
		],
		editorProps: {
			attributes: {
				"aria-label": t({ message: "Message" }),
				class: "min-h-full px-3 py-2 text-sm outline-none",
			},
		},
		onCreate: ({ editor: created }) => onReady?.(created),
		onUpdate: ({ editor: changed }) =>
			onChange({
				html: changed.getHTML(),
				text: changed.getText({ blockSeparator: "\n" }),
			}),
	});

	return (
		<div
			className={cn(
				"flex min-h-0 flex-col rounded-md border border-input bg-transparent focus-within:ring-1 focus-within:ring-ring",
				className,
			)}
		>
			{editor && <MailEditorToolbar editor={editor} />}
			<EditorContent
				editor={editor}
				className={cn(
					"min-h-0 flex-1 cursor-text overflow-y-auto [overflow-wrap:anywhere]",
					"[&_.ProseMirror]:min-h-full [&_p]:my-1 [&_ul]:list-disc [&_ul]:pl-5 [&_ol]:list-decimal [&_ol]:pl-5",
					"[&_blockquote]:border-l-2 [&_blockquote]:border-border [&_blockquote]:pl-3 [&_blockquote]:text-muted-foreground",
					"[&_a]:text-blue-500 [&_a]:underline",
					"[&_p.is-editor-empty:first-child]:before:pointer-events-none [&_p.is-editor-empty:first-child]:before:float-left [&_p.is-editor-empty:first-child]:before:h-0 [&_p.is-editor-empty:first-child]:before:text-muted-foreground [&_p.is-editor-empty:first-child]:before:content-[attr(data-placeholder)]",
				)}
				onClick={() => editor?.commands.focus()}
			/>
		</div>
	);
}
