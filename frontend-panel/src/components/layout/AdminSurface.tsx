import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

export function AdminSurface({
	children,
	className,
	padded = true,
}: {
	children: ReactNode;
	className?: string;
	padded?: boolean;
}) {
	return (
		<div
			className={cn(
				"min-w-0 rounded-xl bg-card text-card-foreground",
				padded && "p-4",
				className,
			)}
		>
			{children}
		</div>
	);
}
