import type { ReactNode } from "react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { Input } from "@/components/ui/input";
import {
	Popover,
	PopoverContent,
	PopoverTrigger,
} from "@/components/ui/popover";
import { cn } from "@/lib/utils";

export type FilterToolbarSearch = {
	value: string;
	onChange: (value: string) => void;
	placeholder: string;
	ariaLabel?: string;
	busy?: boolean;
	inputClassName?: string;
	testId?: string;
};

export function FilterToolbar({
	activeFilterCount = 0,
	actions,
	children,
	className,
	contentClassName,
	contentTestId,
	defaultOpen = false,
	onOpenChange,
	onResetFilters,
	open: controlledOpen,
	search,
}: {
	activeFilterCount?: number;
	actions?: ReactNode;
	children?: ReactNode;
	className?: string;
	contentClassName?: string;
	contentTestId?: string;
	defaultOpen?: boolean;
	onOpenChange?: (open: boolean) => void;
	onResetFilters?: () => void;
	open?: boolean;
	search?: FilterToolbarSearch;
}) {
	const { t } = useTranslation();
	const [uncontrolledOpen, setUncontrolledOpen] = useState(defaultOpen);
	const open = controlledOpen ?? uncontrolledOpen;
	const hasFilters = children !== undefined && children !== null;
	const hasActiveFilters = activeFilterCount > 0;

	function handleOpenChange(nextOpen: boolean) {
		if (controlledOpen === undefined) {
			setUncontrolledOpen(nextOpen);
		}
		onOpenChange?.(nextOpen);
	}

	return (
		<div
			className={cn(
				"flex w-full min-w-0 flex-wrap items-center gap-2",
				className,
			)}
		>
			{search ? (
				<div className="relative ml-auto min-w-[14rem] flex-1 sm:max-w-sm">
					<Icon
						name={search.busy ? "Spinner" : "MagnifyingGlass"}
						aria-hidden="true"
						data-testid={
							search.testId
								? `${search.testId}-${search.busy ? "spinner" : "icon"}`
								: undefined
						}
						className={cn(
							"pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground",
							search.busy && "animate-spin text-primary",
						)}
					/>
					<Input
						value={search.value}
						onChange={(event) => search.onChange(event.currentTarget.value)}
						placeholder={search.placeholder}
						aria-label={search.ariaLabel ?? search.placeholder}
						className={cn("pl-9", search.inputClassName)}
					/>
				</div>
			) : null}
			{hasFilters ? (
				<Popover open={open} onOpenChange={handleOpenChange}>
					<PopoverTrigger
						render={
							<Button
								type="button"
								variant={open || hasActiveFilters ? "secondary" : "outline"}
								size="sm"
								className={cn("h-8 shrink-0 gap-1.5", !search && "ml-auto")}
							/>
						}
					>
						<Icon name="Filter" className="size-4" />
						{t("admin.showFilters")}
						{hasActiveFilters ? (
							<span className="rounded-full bg-primary px-1.5 py-0.5 text-[11px] font-medium text-primary-foreground">
								{activeFilterCount}
							</span>
						) : null}
					</PopoverTrigger>
					<PopoverContent
						align="end"
						className={cn("grid gap-3", contentClassName)}
						data-testid={contentTestId}
					>
						{children}
						{hasActiveFilters && onResetFilters ? (
							<Button
								type="button"
								variant="ghost"
								size="sm"
								className="justify-start px-2 text-xs"
								onClick={() => {
									onResetFilters();
									handleOpenChange(false);
								}}
							>
								{t("admin.clearFilters")}
							</Button>
						) : null}
					</PopoverContent>
				</Popover>
			) : null}
			{actions ? (
				<div className="flex shrink-0 flex-wrap items-center gap-2">
					{actions}
				</div>
			) : null}
		</div>
	);
}
