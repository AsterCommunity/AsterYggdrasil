import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

/**
 * Admin page frame inside the fixed admin app shell. The shell keeps the
 * topbar static and owns the scroll container; this component only provides
 * the shared max width and padding so every admin page lines up.
 */
export function AdminPageShell({
	children,
	className,
}: {
	children: ReactNode;
	className?: string;
}) {
	return (
		<div
			className={cn(
				"mx-auto flex w-full max-w-[96rem] flex-col gap-4 px-4 py-5 sm:px-6 lg:px-8",
				className,
			)}
		>
			{children}
		</div>
	);
}
