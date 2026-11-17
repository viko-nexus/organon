import { Trans } from "@lingui/react/macro";
import { Button } from "@organon/ui/button";
import { Spinner } from "@organon/ui/spinner";
import { cn } from "@organon/ui/utils";

export function SaveButton({
	checking,
	disabled,
	onClick,
}: {
	checking: boolean;
	disabled: boolean;
	onClick: () => void;
}) {
	return (
		<Button
			className="grid place-items-center *:[grid-area:1/1]"
			disabled={disabled || checking}
			onClick={onClick}
			size="sm"
		>
			<span className={cn(checking && "invisible")}>
				<Trans>Save</Trans>
			</span>
			{checking ? <Spinner /> : null}
		</Button>
	);
}
