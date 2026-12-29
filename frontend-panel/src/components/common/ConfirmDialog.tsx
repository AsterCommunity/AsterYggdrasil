import { Button } from "@/components/ui/button";
import {
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from "@/components/ui/dialog";
import { useDialogActivity } from "@/components/ui/dialog-lifecycle";
import { Icon } from "@/components/ui/icon";
import { RetainedDialog } from "@/components/ui/retained-dialog";

export interface ConfirmDialogProps {
	open: boolean;
	onOpenChange: (open: boolean) => void;
	title: string;
	description?: string;
	cancelLabel: string;
	confirmLabel: string;
	onConfirm: () => void;
	variant?: "default" | "destructive";
	loading?: boolean;
	confirmDisabled?: boolean;
}

export function ConfirmDialog(props: ConfirmDialogProps) {
	return (
		<RetainedDialog
			open={props.open}
			target={props}
			onOpenChange={props.onOpenChange}
			contentProps={{ className: "sm:max-w-md" }}
		>
			{(target, control) => (
				<ConfirmDialogContent
					{...target}
					open={control.open}
					onOpenChange={control.onOpenChange}
				/>
			)}
		</RetainedDialog>
	);
}

function ConfirmDialogContent({
	cancelLabel,
	confirmDisabled = false,
	confirmLabel,
	description,
	loading = false,
	onConfirm,
	onOpenChange,
	open,
	title,
	variant = "default",
}: ConfirmDialogProps) {
	const isCurrent = useDialogActivity();

	return (
		<>
			<DialogHeader>
				<DialogTitle>{title}</DialogTitle>
				{description ? (
					<DialogDescription
						className={
							variant === "destructive" ? "text-destructive" : undefined
						}
					>
						{description}
					</DialogDescription>
				) : null}
			</DialogHeader>
			<DialogFooter>
				<Button
					type="button"
					variant="outline"
					disabled={loading}
					onClick={() => onOpenChange(false)}
				>
					{cancelLabel}
				</Button>
				<Button
					type="button"
					variant={variant}
					disabled={loading || confirmDisabled}
					onClick={() => {
						if (!open || !isCurrent()) return;
						onConfirm();
					}}
				>
					{loading ? (
						<Icon name="Spinner" className="mr-2 size-4 animate-spin" />
					) : null}
					{confirmLabel}
				</Button>
			</DialogFooter>
		</>
	);
}
