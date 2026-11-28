import { Trans, useLingui } from "@lingui/react/macro";
import { errorMessage } from "@organon/i18n/errors";
import { useQuery } from "@tanstack/react-query";
import { LuArrowUp, LuHouse } from "react-icons/lu";
import { FileIcon } from "renderer/lib/fileIcons/FileIcon";
import { getHostServiceClientByUrl } from "renderer/lib/host-service-client";
import { LinkIconButton } from "renderer/routes/_authenticated/components/LinkPage/LinkPage";
import { useLocalHostService } from "renderer/routes/_authenticated/providers/LocalHostServiceProvider";
import {
	type LaptopTab,
	useLaptopPanelStore,
} from "renderer/stores/laptop-panel";
import { LaptopFileView } from "./components/LaptopFileView";

const childPath = (folder: string, name: string) =>
	`${folder.endsWith("/") ? folder : `${folder}/`}${name}`;

/** Folders and files on this laptop, from the home folder; a file opens in the tab. */
export function LaptopFiles({ tab }: { tab: LaptopTab }) {
	const { t } = useLingui();
	const update = useLaptopPanelStore((state) => state.update);
	const { activeHostUrl } = useLocalHostService();
	const listing = useQuery({
		enabled: !!activeHostUrl && !tab.file,
		// A folder that cannot be read now will not be readable on a retry.
		retry: false,
		queryKey: ["laptop-files", activeHostUrl, tab.folder ?? null],
		queryFn: () => {
			if (!activeHostUrl) throw new Error("Host unavailable");
			return getHostServiceClientByUrl(
				activeHostUrl,
			).filesystem.browseHost.query({ path: tab.folder });
		},
	});

	if (tab.file) {
		return (
			<LaptopFileView
				path={tab.file}
				onBack={() => update(tab.id, { file: undefined })}
			/>
		);
	}

	const data = listing.data;
	return (
		<div className="flex h-full min-w-0 flex-col">
			<div className="flex h-10 shrink-0 items-center gap-0.5 border-b border-border px-1.5">
				<LinkIconButton
					label={t({ message: "Up" })}
					disabled={!data?.parentPath}
					onClick={() =>
						data?.parentPath && update(tab.id, { folder: data.parentPath })
					}
				>
					<LuArrowUp className="size-3.5" />
				</LinkIconButton>
				<LinkIconButton
					label={t({ message: "Home", context: "directory" })}
					disabled={!data}
					onClick={() => data && update(tab.id, { folder: data.homePath })}
				>
					<LuHouse className="size-3.5" />
				</LinkIconButton>
				<span
					className="mx-1 min-w-0 flex-1 truncate text-xs text-muted-foreground"
					title={data?.path}
				>
					{data?.path}
				</span>
			</div>
			<div className="min-h-0 flex-1 overflow-y-auto p-1">
				{listing.error ? (
					<p className="p-3 text-xs text-destructive">
						{errorMessage(listing.error)}
					</p>
				) : data?.entries.length === 0 ? (
					<p className="p-3 text-xs text-muted-foreground">
						<Trans>Empty</Trans>
					</p>
				) : (
					data?.entries.map((entry) => {
						const path = childPath(data.path, entry.name);
						return (
							<button
								key={entry.name}
								type="button"
								onClick={() =>
									update(
										tab.id,
										entry.isDirectory ? { folder: path } : { file: path },
									)
								}
								className="flex w-full min-w-0 items-center gap-2 rounded-md px-2 py-1 text-left text-sm hover:bg-fill-hover"
							>
								<FileIcon
									fileName={entry.name}
									isDirectory={entry.isDirectory}
									className="size-4 shrink-0"
								/>
								<span className="truncate">{entry.name}</span>
							</button>
						);
					})
				)}
			</div>
		</div>
	);
}
