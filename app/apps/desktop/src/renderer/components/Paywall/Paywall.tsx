import {
	PRO_FEATURES,
	ProFeaturesDialog,
} from "@organon/ui/pro-features-dialog";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import type { GatedFeature } from "./constants";
import { FEATURE_ID_MAP } from "./constants";

type PaywallOptions = {
	feature: GatedFeature;
	context?: Record<string, unknown>;
};

let showPaywallFn: ((options: PaywallOptions) => void) | null = null;

export const Paywall = () => {
	const navigate = useNavigate();
	const [paywallOptions, setPaywallOptions] = useState<PaywallOptions | null>(
		null,
	);
	const [isOpen, setIsOpen] = useState(false);

	showPaywallFn = (options: PaywallOptions) => {
		setPaywallOptions(options);
		setIsOpen(true);
	};

	useEffect(() => {
		return () => {
			showPaywallFn = null;
		};
	}, []);

	const triggerSource = paywallOptions?.feature;
	const initialFeatureId =
		(triggerSource && FEATURE_ID_MAP[triggerSource]) ||
		PRO_FEATURES[0]?.id ||
		"team-collaboration";

	const [selectedFeatureId, setSelectedFeatureId] =
		useState<string>(initialFeatureId);

	useEffect(() => {
		if (paywallOptions?.feature && isOpen) {
			const mappedId =
				FEATURE_ID_MAP[paywallOptions.feature] || PRO_FEATURES[0]?.id;
			if (mappedId) {
				setSelectedFeatureId(mappedId);
			}
		}
	}, [paywallOptions?.feature, isOpen]);

	const handleSelectFeature = (featureId: string) => {
		setSelectedFeatureId(featureId);
	};

	const handleOpenChange = (open: boolean) => {
		if (!open) setIsOpen(false);
	};

	const selectedFeature =
		PRO_FEATURES.find((f) => f.id === selectedFeatureId) || PRO_FEATURES[0];

	if (!selectedFeature) {
		return null;
	}

	const handleUpgrade = () => {
		setIsOpen(false);
		navigate({ to: "/settings/billing/plans" });
	};

	return (
		<ProFeaturesDialog
			open={isOpen}
			onOpenChange={handleOpenChange}
			selectedFeatureId={selectedFeatureId}
			highlightedFeatureId={initialFeatureId}
			onSelectFeature={handleSelectFeature}
			onUpgrade={handleUpgrade}
		/>
	);
};

export const paywall = (
	feature: GatedFeature,
	context?: Record<string, unknown>,
) => {
	if (!showPaywallFn) {
		console.error(
			"[paywall] Paywall not mounted. Make sure to render <Paywall /> in your app",
		);
		return;
	}
	showPaywallFn({ feature, context });
};
