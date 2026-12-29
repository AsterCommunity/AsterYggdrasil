export function parsePageSizeSearchParam<PageSize extends number>(
	rawValue: string | null,
	pageSizeOptions: readonly PageSize[],
	defaultPageSize: PageSize,
): PageSize {
	const parsed = Number(rawValue ?? String(defaultPageSize));

	return pageSizeOptions.includes(parsed as PageSize)
		? (parsed as PageSize)
		: defaultPageSize;
}

export type SortOrder = "asc" | "desc";

export function parseSortSearchParam<SortBy extends string>(
	rawValue: string | null,
	options: readonly SortBy[],
	defaultValue: SortBy,
): SortBy {
	return options.includes(rawValue as SortBy)
		? (rawValue as SortBy)
		: defaultValue;
}

export function parseSortOrderSearchParam(
	rawValue: string | null,
	defaultValue: SortOrder,
): SortOrder {
	return rawValue === "asc" || rawValue === "desc" ? rawValue : defaultValue;
}
