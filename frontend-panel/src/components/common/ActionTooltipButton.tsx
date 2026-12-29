import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import {
	Tooltip,
	TooltipContent,
	TooltipTrigger,
} from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

/**
 * Row action button with the shared hover tooltip (same markup and delay as
 * the Yggdrasil forwarding table). Click events stop at the button so the
 * surrounding clickable row does not see them.
 */
export function ActionTooltipButton({
	children,
	className,
	disabled,
	label,
	onClick,
	tooltip,
}: {
	children: ReactNode;
	className?: string;
	disabled?: boolean;
	label: string;
	onClick: () => void;
	tooltip?: string;
}) {
	return (
		<Tooltip>
			<TooltipTrigger render={<span className="inline-flex size-8" />}>
				<Button
					type="button"
					variant="ghost"
					size="icon"
					aria-label={label}
					disabled={disabled}
					className={cn("text-muted-foreground", className)}
					onClick={(event) => {
						event.stopPropagation();
						onClick();
					}}
				>
					{children}
				</Button>
			</TooltipTrigger>
			<TooltipContent>{tooltip ?? label}</TooltipContent>
		</Tooltip>
	);
}
