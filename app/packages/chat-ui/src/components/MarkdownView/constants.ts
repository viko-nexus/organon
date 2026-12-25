import { remarkLocalPathLinks } from "../../utils/remarkLocalPathLinks";
import { ChatCodeBlock } from "../ChatCodeBlock";
import { ChatInlineCode } from "../ChatInlineCode";
import { ChatLink } from "../ChatLink";
import { ChatTable } from "../ChatMarkdown";

export const CHAT_MARKDOWN_COMPONENTS = {
	code: ChatCodeBlock,
	inlineCode: ChatInlineCode,
	a: ChatLink,
	table: ChatTable,
};

export const CHAT_REMARK_PLUGINS = [remarkLocalPathLinks];
