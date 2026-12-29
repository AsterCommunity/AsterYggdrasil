import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { cn } from "@/lib/utils";
import { AdminPageHeader } from "./AdminPageHeader";
import { AdminReveal } from "./AdminReveal";

interface AdminDetailPageShellProps {
	actions?: ReactNode;
	animate?: boolean;
	backLabel: string;
	children: ReactNode;
	className?: string;
	contentClassName?: string;
	description?: string;
	onBack: () => void;
	title: string;
}

/**
 * Detail/edit page frame shared with Drive: the exit action sits above the
 * title on the left, while page-level actions (refresh, save) stay in the
 * header's action slot.
 */
export function AdminDetailPageShell({
	actions,
	animate = true,
	backLabel,
	children,
	className,
	contentClassName,
	description,
	onBack,
	title,
}: AdminDetailPageShellProps) {
	return (
		<div
			className={cn("flex min-h-0 min-w-0 flex-1 flex-col gap-5", className)}
		>
			{animate ? (
				<>
					<AdminReveal>
						<Button
							type="button"
							variant="ghost"
							size="sm"
							className="-ml-2 text-muted-foreground"
							onClick={onBack}
						>
							<Icon name="ArrowLeft" className="mr-1 size-4" />
							{backLabel}
						</Button>
					</AdminReveal>
					<AdminReveal>
						<AdminPageHeader
							title={title}
							description={description}
							actions={actions}
						/>
					</AdminReveal>
				</>
			) : (
				<>
					<div>
						<Button
							type="button"
							variant="ghost"
							size="sm"
							className="-ml-2 text-muted-foreground"
							onClick={onBack}
						>
							<Icon name="ArrowLeft" className="mr-1 size-4" />
							{backLabel}
						</Button>
					</div>
					<AdminPageHeader
						title={title}
						description={description}
						actions={actions}
					/>
				</>
			)}
			<div className={cn("min-h-0 min-w-0", contentClassName)}>{children}</div>
		</div>
	);
}
