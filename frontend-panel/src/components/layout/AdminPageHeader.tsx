import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

export function AdminPageHeader({
	actions,
	className,
	description,
	title,
	toolbar,
}: {
	actions?: ReactNode;
	className?: string;
	description?: string;
	title: string;
	toolbar?: ReactNode;
}) {
	return (
		<header className={cn("border-b border-border/60 pb-5", className)}>
			<div className="flex min-w-0 flex-col gap-3 md:flex-row md:items-start md:justify-between">
				<div className="min-w-0 max-w-full">
					<h1 className="break-words text-2xl font-semibold tracking-normal text-foreground sm:text-3xl">
						{title}
					</h1>
					{description ? (
						<p className="mt-2 max-w-2xl text-sm leading-6 text-muted-foreground">
							{description}
						</p>
					) : null}
				</div>
				{actions ? (
					<div className="flex max-w-full flex-wrap items-center gap-2 md:shrink-0 md:justify-end">
						{actions}
					</div>
				) : null}
			</div>
			{toolbar ? (
				<div className="mt-4 flex flex-wrap items-center gap-2">{toolbar}</div>
			) : null}
		</header>
	);
}
