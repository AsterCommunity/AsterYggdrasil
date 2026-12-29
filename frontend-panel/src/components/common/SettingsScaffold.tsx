import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

export function SettingsPageIntro({
	title,
	description,
}: {
	title: string;
	description?: string;
}) {
	return (
		<header className="space-y-1">
			<h1 className="text-2xl font-semibold tracking-normal text-foreground sm:text-3xl">
				{title}
			</h1>
			{description ? (
				<p className="text-sm text-muted-foreground">{description}</p>
			) : null}
		</header>
	);
}

export function SettingsSection({
	title,
	description,
	action,
	children,
	className,
	contentClassName,
}: {
	title: string;
	description?: string;
	action?: ReactNode;
	children: ReactNode;
	className?: string;
	contentClassName?: string;
}) {
	// D9 borderless: section titles sit on the page background, spacing does
	// the grouping, and hairline row dividers come from SettingsRow.
	return (
		<section className={cn("flex flex-col", className)}>
			<header className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
				<div className="min-w-0 space-y-1">
					<h2 className="text-base leading-snug font-semibold text-foreground">
						{title}
					</h2>
					{description ? (
						<p className="text-sm text-muted-foreground">{description}</p>
					) : null}
				</div>
				{action ? (
					<div className="flex items-center gap-2 self-start">{action}</div>
				) : null}
			</header>
			<div className={cn("pt-5", contentClassName)}>{children}</div>
		</section>
	);
}

export function SettingsRow({
	label,
	description,
	children,
	className,
	controlClassName,
}: {
	label: string;
	description?: string;
	children: ReactNode;
	className?: string;
	controlClassName?: string;
}) {
	return (
		<div
			className={cn(
				"flex flex-col gap-3 border-b border-border/70 py-4 first:pt-0 last:border-b-0 last:pb-0 md:flex-row md:items-start md:justify-between",
				className,
			)}
		>
			<div className="min-w-0 md:max-w-sm">
				<p className="text-sm font-medium text-foreground">{label}</p>
				{description ? (
					<p className="mt-1 text-sm text-muted-foreground">{description}</p>
				) : null}
			</div>
			<div className={cn("w-full md:max-w-[360px]", controlClassName)}>
				{children}
			</div>
		</div>
	);
}
