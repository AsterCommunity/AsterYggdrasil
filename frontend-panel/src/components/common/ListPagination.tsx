import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@/components/ui/select";
import {
	Tooltip,
	TooltipContent,
	TooltipProvider,
	TooltipTrigger,
} from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

interface ListPaginationProps<PageSize extends number> {
	className?: string;
	currentPage: number;
	nextDisabled: boolean;
	onNext: () => void;
	onPageSizeChange?: (pageSize: PageSize) => void;
	onPrevious: () => void;
	pageSize: PageSize;
	pageSizeOptions?: readonly PageSize[];
	prevDisabled: boolean;
	total: number;
	totalPages: number;
}

export function ListPagination<PageSize extends number>({
	className,
	currentPage,
	nextDisabled,
	onNext,
	onPageSizeChange,
	onPrevious,
	pageSize,
	pageSizeOptions,
	prevDisabled,
	total,
	totalPages,
}: ListPaginationProps<PageSize>) {
	const { t } = useTranslation();

	if (total <= 0) {
		return null;
	}

	const options = (pageSizeOptions ?? []).map((size) => ({
		label: t("admin.pagination.pageSizeOption", { count: size }),
		value: String(size),
	}));
	const showPageSizeSelect = options.length > 1 && onPageSizeChange != null;

	return (
		<div
			className={cn(
				"flex flex-wrap items-center justify-between gap-3 text-sm text-muted-foreground",
				className ?? "px-4 pb-4 md:px-6",
			)}
		>
			<div className="flex min-w-0 flex-wrap items-center gap-3">
				<span className="whitespace-nowrap">
					{t("admin.pagination.entriesPage", {
						current: currentPage,
						pages: totalPages,
						total,
					})}
				</span>
				{showPageSizeSelect ? (
					<Select
						items={options}
						value={String(pageSize)}
						onValueChange={(value) => {
							if (value == null || !onPageSizeChange || !pageSizeOptions) {
								return;
							}
							const parsed = Number(value);
							const matched = pageSizeOptions.find(
								(option) => option === parsed,
							);
							if (matched !== undefined) {
								onPageSizeChange(matched);
							}
						}}
					>
						<SelectTrigger
							width="page-size"
							aria-label={t("admin.pagination.pageSize")}
						>
							<SelectValue />
						</SelectTrigger>
						<SelectContent align="start">
							{options.map((option) => (
								<SelectItem key={option.value} value={option.value}>
									{option.label}
								</SelectItem>
							))}
						</SelectContent>
					</Select>
				) : null}
			</div>
			<TooltipProvider>
				<div className="flex items-center gap-2">
					<Tooltip>
						<TooltipTrigger
							render={
								<Button
									type="button"
									variant="outline"
									size="sm"
									disabled={prevDisabled}
									onClick={onPrevious}
									aria-label={t("admin.pagination.previous")}
								/>
							}
						>
							<Icon name="CaretLeft" className="size-4" />
						</TooltipTrigger>
						{prevDisabled ? (
							<TooltipContent>
								{t("admin.pagination.previousDisabled")}
							</TooltipContent>
						) : null}
					</Tooltip>
					<Tooltip>
						<TooltipTrigger
							render={
								<Button
									type="button"
									variant="outline"
									size="sm"
									disabled={nextDisabled}
									onClick={onNext}
									aria-label={t("admin.pagination.next")}
								/>
							}
						>
							<Icon name="CaretRight" className="size-4" />
						</TooltipTrigger>
						{nextDisabled ? (
							<TooltipContent>
								{t("admin.pagination.nextDisabled")}
							</TooltipContent>
						) : null}
					</Tooltip>
				</div>
			</TooltipProvider>
		</div>
	);
}
