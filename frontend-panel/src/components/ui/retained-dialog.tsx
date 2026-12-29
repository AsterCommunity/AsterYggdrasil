import type { ComponentProps, ReactNode } from "react";
import { Dialog, DialogContent } from "@/components/ui/dialog";
import { DialogLifecycle } from "@/components/ui/dialog-lifecycle";

type DialogContentProps = Omit<
	ComponentProps<typeof DialogContent>,
	"children" | "keepMounted"
>;

/**
 * RAII dialog wrapper shared across the panel: DialogLifecycle owns the last
 * open target and keeps it mounted until the Base UI exit animation completes.
 * Callers clear their source state immediately; the exiting dialog still shows
 * the last real content instead of empty/flickering fallbacks.
 */
export function RetainedDialog<T>({
	children,
	contentProps,
	onOpenChange,
	open,
	target,
}: {
	children: (
		target: T,
		control: { open: boolean; onOpenChange: (open: boolean) => void },
	) => ReactNode;
	contentProps?: DialogContentProps;
	onOpenChange: (open: boolean) => void;
	open: boolean;
	target: T;
}) {
	return (
		<DialogLifecycle open={open} target={target} onOpenChange={onOpenChange}>
			{({ target, active, onOpenChange }) => (
				<Dialog open={active} onOpenChange={onOpenChange}>
					<DialogContent keepMounted {...contentProps}>
						{children(target, { open: active, onOpenChange })}
					</DialogContent>
				</Dialog>
			)}
		</DialogLifecycle>
	);
}
