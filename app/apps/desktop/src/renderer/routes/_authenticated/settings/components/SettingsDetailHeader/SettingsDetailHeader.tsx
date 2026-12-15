import {
	Breadcrumb,
	BreadcrumbItem,
	BreadcrumbLink,
	BreadcrumbList,
	BreadcrumbPage,
	BreadcrumbSeparator,
} from "@organon/ui/breadcrumb";
import type { ReactElement, ReactNode } from "react";

export function SettingsDetailHeader({
	title,
	parentLink,
	icon,
}: {
	title: string;
	parentLink: ReactElement;
	icon?: ReactNode;
}) {
	return (
		<header className="mx-auto w-full max-w-5xl px-6 pt-6">
			<Breadcrumb>
				<BreadcrumbList className="gap-1 text-xs sm:gap-1">
					<BreadcrumbItem>
						<BreadcrumbLink asChild>{parentLink}</BreadcrumbLink>
					</BreadcrumbItem>
					<BreadcrumbSeparator />
					<BreadcrumbItem>
						<BreadcrumbPage>{title}</BreadcrumbPage>
					</BreadcrumbItem>
				</BreadcrumbList>
			</Breadcrumb>
			<div className="mt-3 flex items-center gap-3">
				{icon}
				<h2 className="text-xl font-semibold">{title}</h2>
			</div>
		</header>
	);
}
