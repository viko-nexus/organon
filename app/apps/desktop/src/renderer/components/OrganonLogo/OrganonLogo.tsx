import { Trans } from "@lingui/react/macro";
import { cn } from "@organon/ui/utils";
import { useId } from "react";

interface OrganonLogoProps {
	className?: string;
	gradient?: boolean;
}

export function OrganonLogo({ className, gradient = false }: OrganonLogoProps) {
	const reactId = useId();
	const gradientId = `organon-logo-gradient-${reactId}`;
	const paint = gradient ? `url(#${gradientId})` : "currentColor";

	return (
		<svg
			width="270"
			height="50"
			viewBox="0 0 270 50"
			fill="none"
			xmlns="http://www.w3.org/2000/svg"
			className={cn("text-foreground", className)}
			aria-label="Organon"
		>
			<title>
				<Trans>Organon</Trans>
			</title>
			{gradient && (
				<defs>
					<linearGradient id={gradientId} x1="0%" y1="0%" x2="100%" y2="0%">
						<stop offset="0%" stopColor="currentColor" stopOpacity="0.35" />
						<stop offset="45%" stopColor="currentColor" stopOpacity="0.45" />
						<stop offset="50%" stopColor="currentColor" stopOpacity="1" />
						<stop offset="55%" stopColor="currentColor" stopOpacity="0.45" />
						<stop offset="100%" stopColor="currentColor" stopOpacity="0.35" />
						<animate
							attributeName="x1"
							values="-100%;100%;100%"
							keyTimes="0;0.55;1"
							dur="1.6s"
							repeatCount="indefinite"
						/>
						<animate
							attributeName="x2"
							values="0%;200%;200%"
							keyTimes="0;0.55;1"
							dur="1.6s"
							repeatCount="indefinite"
						/>
					</linearGradient>
				</defs>
			)}
			<g transform="translate(0 1) scale(0.24)">
				<g
					fill="none"
					stroke={paint}
					strokeLinecap="round"
					strokeLinejoin="round"
				>
					<path
						d="M36 36 C58 50 56 64 50 84 C44 106 52 128 72 144 C88 159 112 159 128 144 C148 128 156 106 150 84 C144 64 142 50 164 36"
						strokeWidth="14"
					/>
					<path d="M44 62 L156 62" strokeWidth="12" />
					<path
						d="M84 62 L84 150 M100 62 L100 152 M116 62 L116 150"
						strokeWidth="6"
					/>
				</g>
				<circle cx="34" cy="34" r="9" fill={paint} />
				<circle cx="166" cy="34" r="9" fill={paint} />
			</g>
			<text
				x="62"
				y="37"
				fill={paint}
				fontSize="32"
				fontWeight="600"
				letterSpacing="6"
			>
				{"ORGANON"}
			</text>
		</svg>
	);
}
