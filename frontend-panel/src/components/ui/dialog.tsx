"use client";

import { Dialog as DialogPrimitive } from "@base-ui/react/dialog";
import type * as React from "react";
import {
	createContext,
	type ReactNode,
	useContext,
	useEffect,
	useRef,
	useState,
} from "react";
import { useTranslation } from "react-i18next";
import {
	DialogCompletionBoundary,
	useDialogExitComplete,
} from "@/components/ui/dialog-lifecycle";
import { Icon } from "@/components/ui/icon";
import { cn } from "@/lib/utils";

const DialogRetentionContext = createContext<{
	open: boolean | undefined;
	settledClose: boolean;
}>({ open: undefined, settledClose: false });

function Dialog({
	children,
	onOpenChangeComplete,
	open,
	...props
}: DialogPrimitive.Root.Props) {
	const complete = useDialogExitComplete();
	const [settledClose, setSettledClose] = useState(false);
	useEffect(() => {
		if (open !== false) setSettledClose(false);
	}, [open]);
	return (
		<DialogRetentionContext value={{ open, settledClose }}>
			<DialogPrimitive.Root
				data-slot="dialog"
				{...props}
				open={open}
				onOpenChangeComplete={(nextOpen) => {
					if (open !== undefined && open !== nextOpen) return;
					onOpenChangeComplete?.(nextOpen);
					complete?.(nextOpen);
					if (!nextOpen) setSettledClose(true);
				}}
			>
				{typeof children === "function" ? (
					(payload) => (
						<DialogCompletionBoundary>
							{children(payload)}
						</DialogCompletionBoundary>
					)
				) : (
					<DialogCompletionBoundary>{children}</DialogCompletionBoundary>
				)}
			</DialogPrimitive.Root>
		</DialogRetentionContext>
	);
}

const DialogTrigger = DialogPrimitive.Trigger;
const DialogClose = DialogPrimitive.Close;
const DialogPortal = DialogPrimitive.Portal;

function DialogContent({
	className,
	children,
	keepMounted = false,
	...props
}: DialogPrimitive.Popup.Props & {
	keepMounted?: boolean;
}) {
	const { t } = useTranslation();
	const retention = useContext(DialogRetentionContext);
	const retainedChildrenRef = useRef<ReactNode>(children);
	if (retention.open !== false) {
		retainedChildrenRef.current = children;
	}
	// Keep the last open content through the exit animation even when the
	// caller clears its target state as soon as the dialog closes. The base
	// DialogLifecycle-backed dialogs already do this via RetainedDialog; this
	// covers every remaining Dialog in the app.
	const renderedChildren =
		retention.open === false && !retention.settledClose
			? retainedChildrenRef.current
			: children;

	return (
		<DialogPortal keepMounted={keepMounted}>
			<DialogPrimitive.Backdrop className="fixed inset-0 z-50 bg-background/70 backdrop-blur-sm duration-150 data-open:animate-in data-open:fade-in-0 data-closed:animate-out data-closed:fade-out-0" />
			<DialogPrimitive.Viewport className="fixed inset-0 z-50 grid place-items-center overflow-y-auto p-4">
				<DialogPrimitive.Popup
					data-slot="dialog-content"
					data-theme-surface="overlay"
					className={cn(
						"relative grid max-h-[min(720px,calc(100dvh-2rem))] w-full max-w-lg gap-4 overflow-hidden rounded-xl border border-border/70 bg-popover p-5 text-popover-foreground shadow-2xl ring-1 ring-foreground/5 duration-150 outline-none data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-closed:animate-out data-closed:fade-out-0 data-closed:zoom-out-95",
						className,
					)}
					{...props}
				>
					{renderedChildren}
					<DialogPrimitive.Close
						className="absolute top-3 right-3 inline-flex size-8 items-center justify-center rounded-lg text-muted-foreground transition-colors hover:bg-accent hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/30 focus-visible:outline-none"
						aria-label={t("common.close")}
					>
						<Icon name="X" className="size-4" />
					</DialogPrimitive.Close>
				</DialogPrimitive.Popup>
			</DialogPrimitive.Viewport>
		</DialogPortal>
	);
}

function DialogHeader({ className, ...props }: React.ComponentProps<"div">) {
	return (
		<div className={cn("grid gap-1.5 pr-8 text-left", className)} {...props} />
	);
}

function DialogFooter({ className, ...props }: React.ComponentProps<"div">) {
	return (
		<div
			className={cn(
				"flex flex-col-reverse gap-2 border-t border-border/70 pt-4 sm:flex-row sm:justify-end",
				className,
			)}
			{...props}
		/>
	);
}

function DialogTitle({ className, ...props }: DialogPrimitive.Title.Props) {
	return (
		<DialogPrimitive.Title
			className={cn("text-lg font-semibold tracking-normal", className)}
			{...props}
		/>
	);
}

function DialogDescription({
	className,
	...props
}: DialogPrimitive.Description.Props) {
	return (
		<DialogPrimitive.Description
			className={cn("text-sm text-muted-foreground", className)}
			{...props}
		/>
	);
}

export {
	Dialog,
	DialogClose,
	DialogContent,
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogPortal,
	DialogTitle,
	DialogTrigger,
};
