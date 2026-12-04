"use client";

import { Trans } from "@lingui/react/macro";
import { Button, type buttonVariants } from "@organon/ui/button";
import { Checkbox } from "@organon/ui/checkbox";
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from "@organon/ui/dialog";
import { Label } from "@organon/ui/label";
import type { VariantProps } from "class-variance-authority";
import { type ReactNode, useRef, useState } from "react";

type AlertActionVariant = NonNullable<
	VariantProps<typeof buttonVariants>["variant"]
>;

interface AlertActionContext {
	/** Checked state of the optional "don't ask again"-style checkbox. */
	checkboxChecked: boolean;
}

interface AlertAction {
	label: string;
	variant?: AlertActionVariant;
	onClick?: (ctx: AlertActionContext) => void | Promise<void>;
}

interface AlertCheckbox {
	label: string;
	defaultChecked?: boolean;
}

type AlertOptions = {
	title: string;
	description: string;
	/** Structured content below the description, such as a list of consequences. */
	details?: ReactNode;
	actions: AlertAction[];
	/** Optional checkbox rendered above the actions (e.g. "Don't ask again"). */
	checkbox?: AlertCheckbox;
	/**
	 * Called when the dialog is dismissed without triggering an action (Escape /
	 * outside-click). Lets callers resolve their promise as "cancelled" instead
	 * of hanging forever.
	 */
	onDismiss?: () => void;
};

let showAlertFn: ((options: AlertOptions) => void) | null = null;

const Alerter = () => {
	const [alertOptions, setAlertOptions] = useState<AlertOptions | null>(null);
	const [isOpen, setIsOpen] = useState(false);
	const [loadingIndex, setLoadingIndex] = useState<number | null>(null);
	const [checkboxChecked, setCheckboxChecked] = useState(false);
	// Tracks whether the current open cycle was resolved by an action, so the
	// close handler knows whether to treat the close as a dismissal.
	const [actionTaken, setActionTaken] = useState(false);
	const currentAlert = useRef<{ options: AlertOptions } | null>(null);

	showAlertFn = (options) => {
		const previous = currentAlert.current;
		currentAlert.current = { options };
		previous?.options.onDismiss?.();
		setAlertOptions(options);
		setLoadingIndex(null);
		setCheckboxChecked(options.checkbox?.defaultChecked ?? false);
		setActionTaken(false);
		setIsOpen(true);
	};

	const handleAction = async (action: AlertAction, index: number) => {
		const owner = currentAlert.current;
		setLoadingIndex(index);
		try {
			setActionTaken(true);
			await action.onClick?.({ checkboxChecked });
			if (currentAlert.current === owner) {
				currentAlert.current = null;
				setIsOpen(false);
				setLoadingIndex(null);
			}
		} catch (error) {
			if (currentAlert.current === owner) setActionTaken(false);
			console.error("[alert] Action failed:", error);
		} finally {
			if (currentAlert.current === owner) setLoadingIndex(null);
		}
	};

	const handleClose = () => {
		if (loadingIndex !== null) return;
		currentAlert.current = null;
		setIsOpen(false);
		if (!actionTaken) alertOptions?.onDismiss?.();
	};

	if (!alertOptions) return null;

	const actions = [...alertOptions.actions].reverse();

	return (
		<Dialog
			modal={true}
			open={isOpen}
			onOpenChange={(open) => !open && handleClose()}
		>
			<DialogContent showCloseButton={false}>
				<DialogHeader>
					<DialogTitle>{alertOptions.title}</DialogTitle>
					<DialogDescription>{alertOptions.description}</DialogDescription>
				</DialogHeader>
				{alertOptions.details}
				{alertOptions.checkbox && (
					<Label className="flex items-center gap-2 text-sm font-normal">
						<Checkbox
							checked={checkboxChecked}
							onCheckedChange={(checked) =>
								setCheckboxChecked(checked === true)
							}
						/>
						{alertOptions.checkbox.label}
					</Label>
				)}
				<DialogFooter>
					{actions.map((action, i) => (
						<Button
							key={action.label}
							variant={action.variant ?? "default"}
							onClick={() => handleAction(action, i)}
							disabled={loadingIndex !== null}
						>
							{loadingIndex === i ? <Trans>Loading...</Trans> : action.label}
						</Button>
					))}
				</DialogFooter>
			</DialogContent>
		</Dialog>
	);
};

/** Returns true if the dialog was shown, false if no <Alerter /> is mounted. */
const alert = (options: AlertOptions): boolean => {
	if (!showAlertFn) {
		console.error(
			"[alert] Alerter not mounted. Make sure to render <Alerter /> in your app",
		);
		return false;
	}
	showAlertFn(options);
	return true;
};

export { Alerter, alert };
export type {
	AlertAction,
	AlertActionContext,
	AlertActionVariant,
	AlertOptions,
};
