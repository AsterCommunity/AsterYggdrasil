import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Icon } from "@/components/ui/icon";
import { Input } from "@/components/ui/input";
import {
	TextureTagChips,
	TextureTagPickerList,
} from "@/components/yggdrasil/TextureTagList";
import { cn } from "@/lib/utils";
import type {
	MinecraftTextureTagInfo,
	MinecraftTextureType,
	TextureTagSearchMethod,
} from "@/types/api";

const TAG_FILTER_SEARCH_DEBOUNCE_MS = 180;

export type TextureTypeFilter = MinecraftTextureType | "all";

export function TextureTagFilterPanel({
	searchMethod,
	selectedIds,
	selectedTags,
	hasMore,
	loading,
	tags,
	textureType,
	onLoadMore,
	onSearchQueryChange,
	onSearchMethodChange,
	onSelectedIdsChange,
	onTextureTypeChange,
}: {
	searchMethod: TextureTagSearchMethod;
	selectedIds: number[];
	selectedTags: MinecraftTextureTagInfo[];
	hasMore: boolean;
	loading: boolean;
	tags: MinecraftTextureTagInfo[];
	textureType?: TextureTypeFilter;
	onLoadMore: () => void;
	onSearchQueryChange: (query: string) => void;
	onSearchMethodChange: (method: TextureTagSearchMethod) => void;
	onSelectedIdsChange: (selectedIds: number[]) => void;
	onTextureTypeChange?: (type: TextureTypeFilter) => void;
}) {
	const { t } = useTranslation();
	const [query, setQuery] = useState("");
	const [debouncedQuery, setDebouncedQuery] = useState("");
	const showTypeFilter = textureType !== undefined && onTextureTypeChange;

	useEffect(() => {
		const timer = window.setTimeout(() => {
			setDebouncedQuery(query.trim());
		}, TAG_FILTER_SEARCH_DEBOUNCE_MS);
		return () => window.clearTimeout(timer);
	}, [query]);

	useEffect(() => {
		onSearchQueryChange(debouncedQuery);
	}, [debouncedQuery, onSearchQueryChange]);

	function toggleTag(tagId: number) {
		onSelectedIdsChange(
			selectedIds.includes(tagId)
				? selectedIds.filter((id) => id !== tagId)
				: [...selectedIds, tagId],
		);
	}

	return (
		<>
			{showTypeFilter ? (
				<div className="grid gap-1.5">
					<div className="text-xs font-medium text-muted-foreground">
						{t("wardrobe.typeFilterLabel")}
					</div>
					<div className="grid grid-cols-3 gap-1 rounded-lg border border-border/70 bg-muted/30 p-1">
						{(["all", "skin", "cape"] as const).map((option) => (
							<button
								key={option}
								type="button"
								aria-pressed={textureType === option}
								className={cn(
									"h-8 rounded-md px-2 text-sm font-medium transition-colors focus-visible:outline-none focus-visible:ring-3 focus-visible:ring-ring/35",
									textureType === option
										? "bg-background text-foreground shadow-xs"
										: "text-muted-foreground hover:bg-background/60",
								)}
								onClick={() => onTextureTypeChange(option)}
							>
								{option === "all"
									? t("wardrobe.filterTypeAll")
									: t(`wardrobe.type.${option}`)}
							</button>
						))}
					</div>
				</div>
			) : null}
			<div className="text-sm font-medium">{t("wardrobe.tags")}</div>
			{selectedTags.length > 0 ? (
				<div className="max-h-[10.5rem] overflow-y-auto pr-1">
					<TextureTagChips tags={selectedTags} />
				</div>
			) : (
				<div className="text-xs text-muted-foreground">
					{t("wardrobe.tagFilterAll")}
				</div>
			)}
			<div className="grid grid-cols-2 gap-1 rounded-lg border border-border/70 bg-muted/30 p-1">
				{(["all", "any"] as const).map((method) => (
					<button
						key={method}
						type="button"
						className={cn(
							"h-8 rounded-md px-2 text-sm font-medium transition-colors focus-visible:outline-none focus-visible:ring-3 focus-visible:ring-ring/35",
							searchMethod === method
								? "bg-background text-foreground shadow-xs"
								: "text-muted-foreground hover:bg-background/60",
						)}
						onClick={() => onSearchMethodChange(method)}
					>
						{t(`wardrobe.tagSearchMethod.${method}`)}
					</button>
				))}
			</div>
			<div className="relative">
				<Icon
					name="MagnifyingGlass"
					className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-foreground"
				/>
				<Input
					type="search"
					value={query}
					placeholder={t("wardrobe.tagSearchPlaceholder")}
					className="h-9 pl-8"
					onChange={(event) => setQuery(event.currentTarget.value)}
				/>
			</div>
			<TextureTagPickerList
				className="min-h-0 max-h-[min(14rem,28vh)]"
				emptyLabel={
					debouncedQuery
						? t("wardrobe.noTagSearchResults")
						: t("wardrobe.noAvailableTags")
				}
				hasMore={hasMore}
				loading={loading}
				loadingLabel={t("common.loading")}
				selectedIds={selectedIds}
				tags={tags}
				onLoadMore={onLoadMore}
				onToggle={toggleTag}
			/>
			<div className="text-xs leading-5 text-muted-foreground">
				{t(`wardrobe.tagFilterHint.${searchMethod}`)}
			</div>
		</>
	);
}
