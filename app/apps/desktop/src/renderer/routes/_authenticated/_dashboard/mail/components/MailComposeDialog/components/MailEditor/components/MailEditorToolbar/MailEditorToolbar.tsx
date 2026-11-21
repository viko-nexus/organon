import { useLingui } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import {
	DropdownMenu,
	DropdownMenuContent,
	DropdownMenuItem,
	DropdownMenuTrigger,
} from "@organon/ui/dropdown-menu";
import { Input } from "@organon/ui/input";
import { type Editor, useEditorState } from "@tiptap/react";
import { useState } from "react";
import {
	LuBold,
	LuItalic,
	LuLink,
	LuList,
	LuListOrdered,
	LuPalette,
	LuQuote,
	LuRemoveFormatting,
	LuStrikethrough,
	LuUnderline,
} from "react-icons/lu";
import { MailToolbarButton } from "./components/MailToolbarButton";

const COLORS = [
	"#1f1f1f",
	"#d93025",
	"#e37400",
	"#188038",
	"#1a73e8",
	"#9334e6",
];

export function MailEditorToolbar({ editor }: { editor: Editor }) {
	const { t } = useLingui();
	const [linkDraft, setLinkDraft] = useState<string | null>(null);
	const state = useEditorState({
		editor,
		selector: ({ editor: current }) => ({
			bold: current.isActive("bold"),
			italic: current.isActive("italic"),
			underline: current.isActive("underline"),
			strike: current.isActive("strike"),
			bulletList: current.isActive("bulletList"),
			orderedList: current.isActive("orderedList"),
			blockquote: current.isActive("blockquote"),
			link: current.isActive("link"),
		}),
	});
	const chain = () => editor.chain().focus();

	const applyLink = () => {
		const href = (linkDraft ?? "").trim();
		if (href) chain().extendMarkRange("link").setLink({ href }).run();
		else chain().extendMarkRange("link").unsetLink().run();
		setLinkDraft(null);
	};

	return (
		<div className="border-b border-border">
			<div className="flex flex-wrap items-center gap-0.5 px-1.5 py-1">
				<MailToolbarButton
					label={t({ message: "Bold" })}
					icon={LuBold}
					isActive={state.bold}
					onClick={() => chain().toggleBold().run()}
				/>
				<MailToolbarButton
					label={t({ message: "Italic" })}
					icon={LuItalic}
					isActive={state.italic}
					onClick={() => chain().toggleItalic().run()}
				/>
				<MailToolbarButton
					label={t({ message: "Underline" })}
					icon={LuUnderline}
					isActive={state.underline}
					onClick={() => chain().toggleUnderline().run()}
				/>
				<MailToolbarButton
					label={t({ message: "Strikethrough" })}
					icon={LuStrikethrough}
					isActive={state.strike}
					onClick={() => chain().toggleStrike().run()}
				/>
				<DropdownMenu>
					<DropdownMenuTrigger asChild>
						<button
							type="button"
							aria-label={t({ message: "Text color" })}
							onMouseDown={(event) => event.preventDefault()}
							className="flex size-7 items-center justify-center rounded text-muted-foreground hover:bg-fill-hover hover:text-foreground"
						>
							<LuPalette className="size-4" />
						</button>
					</DropdownMenuTrigger>
					<DropdownMenuContent className="flex gap-1 p-1.5">
						{COLORS.map((color) => (
							<DropdownMenuItem
								key={color}
								aria-label={color}
								className="size-6 rounded-full p-0"
								style={{ backgroundColor: color }}
								onSelect={() => chain().setColor(color).run()}
							/>
						))}
					</DropdownMenuContent>
				</DropdownMenu>
				<span className="mx-1 h-4 w-px bg-border" />
				<MailToolbarButton
					label={t({ message: "Bulleted list" })}
					icon={LuList}
					isActive={state.bulletList}
					onClick={() => chain().toggleBulletList().run()}
				/>
				<MailToolbarButton
					label={t({ message: "Numbered list" })}
					icon={LuListOrdered}
					isActive={state.orderedList}
					onClick={() => chain().toggleOrderedList().run()}
				/>
				<MailToolbarButton
					label={t({ message: "Quote" })}
					icon={LuQuote}
					isActive={state.blockquote}
					onClick={() => chain().toggleBlockquote().run()}
				/>
				<MailToolbarButton
					label={t({ message: "Link" })}
					icon={LuLink}
					isActive={state.link}
					onClick={() => setLinkDraft(editor.getAttributes("link").href ?? "")}
				/>
				<span className="mx-1 h-4 w-px bg-border" />
				<MailToolbarButton
					label={t({ message: "Clear formatting" })}
					icon={LuRemoveFormatting}
					onClick={() => chain().unsetAllMarks().clearNodes().run()}
				/>
			</div>
			{linkDraft !== null && (
				<div className="flex items-center gap-2 border-t border-border px-2 py-1.5">
					<Input
						autoFocus
						aria-label={t({ message: "Link address" })}
						placeholder="https://"
						className="h-7 text-xs"
						value={linkDraft}
						onChange={(event) => setLinkDraft(event.target.value)}
						onKeyDown={(event) => {
							if (event.key === "Enter") {
								event.preventDefault();
								applyLink();
							} else if (event.key === "Escape") {
								event.stopPropagation();
								setLinkDraft(null);
							}
						}}
					/>
					<Button size="sm" className="h-7" onClick={applyLink}>
						{t({ message: "Apply" })}
					</Button>
				</div>
			)}
		</div>
	);
}
