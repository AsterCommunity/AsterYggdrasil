import { FilterToolbar } from "@/components/common/FilterToolbar";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@/components/ui/select";

interface AdminTaskFiltersToolbarProps {
	activeFilterCount: number;
	onResetFilters: () => void;
	onStatusChange: (value: string | null) => void;
	statusFilter: string;
	statusOptions: ReadonlyArray<{ label: string; value: string }>;
	statusLabel: string;
}

export function AdminTaskFiltersToolbar({
	activeFilterCount,
	onResetFilters,
	onStatusChange,
	statusFilter,
	statusOptions,
	statusLabel,
}: AdminTaskFiltersToolbarProps) {
	return (
		<FilterToolbar
			activeFilterCount={activeFilterCount}
			onResetFilters={onResetFilters}
		>
			<div className="grid gap-1.5">
				<div className="text-xs font-medium text-muted-foreground">
					{statusLabel}
				</div>
				<Select
					items={statusOptions}
					value={statusFilter}
					onValueChange={onStatusChange}
				>
					<SelectTrigger width="full" aria-label={statusLabel}>
						<SelectValue />
					</SelectTrigger>
					<SelectContent align="start">
						{statusOptions.map((option) => (
							<SelectItem key={option.value} value={option.value}>
								{option.label}
							</SelectItem>
						))}
					</SelectContent>
				</Select>
			</div>
		</FilterToolbar>
	);
}
