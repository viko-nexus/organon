import type { LinkUnfurl } from "../../../../utils/linkUnfurl";
import { useChatHost } from "../../../ChatHost";

const ICON_CLASSNAME =
	"mr-1 inline-block size-[1.05em] object-contain align-[-0.15em]";

export function LinkUnfurlIcon({ icon }: { icon: LinkUnfurl["icon"] }) {
	const { FileIcon, pluginIconUrl, useIsDarkTheme } = useChatHost();
	const isDark = useIsDarkTheme();
	if (icon.kind === "file") {
		return <FileIcon className={ICON_CLASSNAME} fileName={icon.fileName} />;
	}
	return (
		<img
			alt=""
			className={ICON_CLASSNAME}
			draggable={false}
			src={pluginIconUrl(icon.name, isDark)}
		/>
	);
}
