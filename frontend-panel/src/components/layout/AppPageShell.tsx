import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

/**
 * The single page frame for both the Personal Space and the admin area.
 * Canonical metrics: max-w-[96rem], px-4 sm:px-6 lg:px-8, py-5 sm:py-6,
 * flex-col gap-5. Pages may adjust internal gaps but keep these edges so
 * every page's left/right margins line up.
 */
export function AppPageShell({
	children,
	className,
}: {
	children: ReactNode;
	className?: string;
}) {
	return (
		<div
			className={cn(
				"mx-auto flex w-full max-w-[96rem] flex-col gap-5 px-4 py-5 sm:px-6 sm:py-6 lg:px-8",
				className,
			)}
		>
			{children}
		</div>
	);
}
