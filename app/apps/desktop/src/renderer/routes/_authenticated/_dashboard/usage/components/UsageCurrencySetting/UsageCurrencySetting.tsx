import { Trans, useLingui } from "@lingui/react/macro";
import { Input } from "@organon/ui/input";
import { Label } from "@organon/ui/label";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@organon/ui/select";
import { useState } from "react";
import { useSettings } from "renderer/stores/settings";

const CURRENCIES = ["USD", "IDR"] as const;

export function UsageCurrencySetting() {
	const { t } = useLingui();
	const currency = useSettings((s) => s.usageCurrency);
	const rate = useSettings((s) => s.usdToIdr);
	const updateSetting = useSettings((s) => s.update);
	const rateLabel = t({ message: "Rupiah per US dollar" });
	// Saved on blur or Enter: each saved change redraws the Usage page once.
	const [draft, setDraft] = useState(rate === null ? "" : String(rate));
	const commit = () => {
		const value = Number(draft);
		const next = Number.isFinite(value) && value > 0 ? value : null;
		setDraft(next === null ? "" : String(next));
		if (next !== rate) updateSetting("usdToIdr", next);
	};

	return (
		<div className="flex shrink-0 items-center gap-2">
			<Label htmlFor="usage-currency" className="text-xs text-muted-foreground">
				<Trans>Currency</Trans>
			</Label>
			<Select
				value={currency}
				onValueChange={(value) =>
					updateSetting("usageCurrency", value as (typeof CURRENCIES)[number])
				}
			>
				<SelectTrigger id="usage-currency" size="sm" className="w-20 text-xs">
					<SelectValue />
				</SelectTrigger>
				<SelectContent>
					{CURRENCIES.map((code) => (
						<SelectItem key={code} value={code}>
							{code}
						</SelectItem>
					))}
				</SelectContent>
			</Select>
			{currency === "IDR" && (
				<Input
					type="number"
					min={1}
					inputMode="decimal"
					aria-label={rateLabel}
					placeholder={rateLabel}
					value={draft}
					onChange={(event) => setDraft(event.target.value)}
					onBlur={commit}
					onKeyDown={(event) => {
						if (event.key === "Enter") commit();
					}}
					className="h-7 w-40 text-xs"
				/>
			)}
		</div>
	);
}
