import { cn } from "@organon/ui/utils";

interface OrganonIconProps {
	className?: string;
}

export function OrganonIcon({ className }: OrganonIconProps) {
	return (
		<svg
			viewBox="20 22 160 160"
			fill="none"
			xmlns="http://www.w3.org/2000/svg"
			className={cn("text-[#eae8e6]", className)}
			aria-label="Organon"
		>
			{/* The product name never translates (packages/i18n/glossary.md), so
			    it stays a literal rather than a catalog message. */}
			<title>{"Organon"}</title>
			<g transform="translate(0 6)">
				<g stroke="currentColor" strokeLinecap="round" strokeLinejoin="round">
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
				<circle cx="34" cy="34" r="9" fill="currentColor" />
				<circle cx="166" cy="34" r="9" fill="currentColor" />
			</g>
		</svg>
	);
}
