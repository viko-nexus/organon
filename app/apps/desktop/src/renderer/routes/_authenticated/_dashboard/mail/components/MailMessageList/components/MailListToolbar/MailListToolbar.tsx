import { Trans, useLingui } from "@lingui/react/macro";
import { Checkbox } from "@organon/ui/checkbox";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@organon/ui/select";
import { LuArchive, LuMail, LuMailOpen, LuTrash2 } from "react-icons/lu";
import type { MailSortOrder } from "shared/mail/selection";
import { MailBulkButton } from "./components/MailBulkButton";

export type MailListFilter = "all" | "unread" | "flagged";
export type MailBulkAction = "read" | "unread" | "archive" | "trash";

export function MailListToolbar({
	checkedCount,
	visibleCount,
	filter,
	sort,
	isBusy,
	onToggleAll,
	onFilter,
	onSort,
	onBulk,
}: {
	checkedCount: number;
	visibleCount: number;
	filter: MailListFilter;
	sort: MailSortOrder;
	isBusy: boolean;
	onToggleAll: () => void;
	onFilter: (filter: MailListFilter) => void;
	onSort: (sort: MailSortOrder) => void;
	onBulk: (action: MailBulkAction) => void;
}) {
	const { t } = useLingui();
	const allChecked = visibleCount > 0 && checkedCount === visibleCount;
	return (
		<div className="flex h-10 items-center gap-2 border-b border-border px-2">
			<Checkbox
				aria-label={t({ message: "Select all" })}
				checked={allChecked ? true : checkedCount > 0 ? "indeterminate" : false}
				disabled={visibleCount === 0}
				onClick={onToggleAll}
			/>
			{checkedCount > 0 ? (
				<>
					<span className="flex-1 text-xs text-muted-foreground">
						<Trans>{checkedCount} selected</Trans>
					</span>
					<MailBulkButton
						label={t({ message: "Mark as read" })}
						icon={LuMailOpen}
						disabled={isBusy}
						onClick={() => onBulk("read")}
					/>
					<MailBulkButton
						label={t({ message: "Mark as unread" })}
						icon={LuMail}
						disabled={isBusy}
						onClick={() => onBulk("unread")}
					/>
					<MailBulkButton
						label={t({ message: "Archive" })}
						icon={LuArchive}
						disabled={isBusy}
						onClick={() => onBulk("archive")}
					/>
					<MailBulkButton
						label={t({ message: "Delete" })}
						icon={LuTrash2}
						disabled={isBusy}
						onClick={() => onBulk("trash")}
					/>
				</>
			) : (
				<>
					<Select
						value={filter}
						onValueChange={(value) => onFilter(value as MailListFilter)}
					>
						<SelectTrigger
							aria-label={t({ message: "Show" })}
							className="h-7 flex-1 text-xs"
						>
							<SelectValue />
						</SelectTrigger>
						<SelectContent>
							<SelectItem value="all">
								<Trans>All mail</Trans>
							</SelectItem>
							<SelectItem value="unread">
								<Trans>Unread</Trans>
							</SelectItem>
							<SelectItem value="flagged">
								<Trans>Starred</Trans>
							</SelectItem>
						</SelectContent>
					</Select>
					<Select
						value={sort}
						onValueChange={(value) => onSort(value as MailSortOrder)}
					>
						<SelectTrigger
							aria-label={t({ message: "Sort by" })}
							className="h-7 flex-1 text-xs"
						>
							<SelectValue />
						</SelectTrigger>
						<SelectContent>
							<SelectItem value="newest">
								<Trans>Newest first</Trans>
							</SelectItem>
							<SelectItem value="oldest">
								<Trans>Oldest first</Trans>
							</SelectItem>
							<SelectItem value="sender">
								<Trans>Sender A–Z</Trans>
							</SelectItem>
							<SelectItem value="unread">
								<Trans>Unread first</Trans>
							</SelectItem>
						</SelectContent>
					</Select>
				</>
			)}
		</div>
	);
}
