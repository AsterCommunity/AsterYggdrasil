import { useTranslation } from "react-i18next";
import { FilterToolbar } from "@/components/common/FilterToolbar";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@/components/ui/select";

interface UserFilterOption {
	label: string;
	value: string;
}

export function AdminUserFiltersToolbar({
	activeFilterCount,
	keyword,
	onKeywordChange,
	onResetFilters,
	onRoleChange,
	onStandingChange,
	onStatusChange,
	role,
	roleOptions,
	standing,
	standingOptions,
	status,
	statusOptions,
}: {
	activeFilterCount: number;
	keyword: string;
	onKeywordChange: (value: string) => void;
	onResetFilters: () => void;
	onRoleChange: (value: string | null) => void;
	onStandingChange: (value: string | null) => void;
	onStatusChange: (value: string | null) => void;
	role: string;
	roleOptions: ReadonlyArray<UserFilterOption>;
	standing: string;
	standingOptions: ReadonlyArray<UserFilterOption>;
	status: string;
	statusOptions: ReadonlyArray<UserFilterOption>;
}) {
	const { t } = useTranslation();

	return (
		<FilterToolbar
			activeFilterCount={activeFilterCount}
			onResetFilters={onResetFilters}
			search={{
				value: keyword,
				onChange: onKeywordChange,
				placeholder: t("admin.users.searchPlaceholder"),
			}}
		>
			<div className="grid gap-1.5">
				<div className="text-xs font-medium text-muted-foreground">
					{t("admin.users.roleLabel")}
				</div>
				<Select items={roleOptions} value={role} onValueChange={onRoleChange}>
					<SelectTrigger width="full" aria-label={t("admin.users.roleLabel")}>
						<SelectValue />
					</SelectTrigger>
					<SelectContent align="start">
						{roleOptions.map((option) => (
							<SelectItem key={option.value} value={option.value}>
								{option.label}
							</SelectItem>
						))}
					</SelectContent>
				</Select>
			</div>
			<div className="grid gap-1.5">
				<div className="text-xs font-medium text-muted-foreground">
					{t("admin.users.statusLabel")}
				</div>
				<Select
					items={statusOptions}
					value={status}
					onValueChange={onStatusChange}
				>
					<SelectTrigger width="full" aria-label={t("admin.users.statusLabel")}>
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
			<div className="grid gap-1.5">
				<div className="text-xs font-medium text-muted-foreground">
					{t("admin.users.emailStandingFilterLabel")}
				</div>
				<Select
					items={standingOptions}
					value={standing}
					onValueChange={onStandingChange}
				>
					<SelectTrigger
						width="full"
						aria-label={t("admin.users.emailStandingFilterLabel")}
					>
						<SelectValue />
					</SelectTrigger>
					<SelectContent align="start">
						{standingOptions.map((option) => (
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
