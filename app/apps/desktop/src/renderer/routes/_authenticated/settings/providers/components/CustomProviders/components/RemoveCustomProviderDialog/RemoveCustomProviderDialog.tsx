import { Trans } from "@lingui/react/macro";
import {
	AlertDialog,
	AlertDialogAction,
	AlertDialogDescription,
	AlertDialogFooter,
	AlertDialogHeader,
	AlertDialogTitle,
	EnterEnabledAlertDialogContent,
} from "@organon/ui/alert-dialog";
import { Button } from "@organon/ui/button";

/** Confirms removing a custom provider, its roles and its Keychain key. */
export function RemoveCustomProviderDialog({
	label,
	onOpenChange,
	onConfirm,
	isRemoving,
}: {
	/** The provider to remove; null keeps the dialog closed. */
	label: string | null;
	onOpenChange: (open: boolean) => void;
	onConfirm: () => void;
	isRemoving: boolean;
}) {
	return (
		<AlertDialog open={label !== null} onOpenChange={onOpenChange}>
			<EnterEnabledAlertDialogContent className="max-w-[380px] gap-0 p-0">
				<AlertDialogHeader className="px-4 pt-4 pb-2">
					<AlertDialogTitle className="font-medium">
						<Trans>Remove {label}?</Trans>
					</AlertDialogTitle>
					<AlertDialogDescription>
						<Trans>
							Deletes this provider, its roles, and its API key from the
							Keychain. Running agents on it keep going until they stop.
						</Trans>
					</AlertDialogDescription>
				</AlertDialogHeader>
				<AlertDialogFooter className="flex-row justify-end gap-2 px-4 pt-2 pb-4">
					<Button
						variant="ghost"
						size="sm"
						className="h-7 px-3 text-xs"
						onClick={() => onOpenChange(false)}
					>
						<Trans>Cancel</Trans>
					</Button>
					<AlertDialogAction
						variant="destructive"
						size="sm"
						className="h-7 px-3 text-xs"
						disabled={isRemoving}
						onClick={onConfirm}
					>
						<Trans>Remove</Trans>
					</AlertDialogAction>
				</AlertDialogFooter>
			</EnterEnabledAlertDialogContent>
		</AlertDialog>
	);
}
