import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { DateTimeText } from "@/components/common/DateTimeText";
import { ListPagination } from "@/components/common/ListPagination";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { Input } from "@/components/ui/input";
import { Skeleton } from "@/components/ui/skeleton";
import { TextureTagFilterPopover } from "@/components/yggdrasil/TextureTagFilterPopover";
import { cn } from "@/lib/utils";
import type {
	MinecraftTextureTagInfo,
	MinecraftWardrobeTextureMetadata,
	TextureTagSearchMethod,
} from "@/types/api";
import type { WardrobeTextureTypeFilter } from "./useTextureWardrobePageController";
import { WardrobeTextureCard } from "./WardrobeTextureCard";

const WARDROBE_PAGE_SIZE_OPTIONS = [10, 20] as const;

export function WardrobeListSection({
	draftTagIds,
	hasMoreTags,
	loading,
	onClearTagFilter,
	onChangeTagSearchMethod,
	onBindTexture,
	onDeleteTexture,
	onEditTexture,
	onLoadMoreTags,
	onOpenTagFilter,
	onPageSizeChange,
	onQueryChange,
	onReload,
	onSearchQueryChange,
	onSelectedTagIdsChange,
	onTextureTypeChange,
	onTextureSelect,
	onUpload,
	openUploadDialog,
	pageSize,
	query,
	searchBusy,
	selectedTags,
	tagFilterOpen,
	tagLoading,
	tagSearchMethod,
	tags,
	textureList,
	textureTypeFilter,
	previewTextureId,
	uploading,
}: {
	textureTypeFilter: WardrobeTextureTypeFilter;
	draftTagIds: number[];
	hasMoreTags: boolean;
	loading: boolean;
	onClearTagFilter: () => void;
	onChangeTagSearchMethod: (method: TextureTagSearchMethod) => void;
	onBindTexture: (texture: MinecraftWardrobeTextureMetadata) => void;
	onDeleteTexture: (texture: MinecraftWardrobeTextureMetadata) => void;
	onEditTexture: (texture: MinecraftWardrobeTextureMetadata) => void;
	onLoadMoreTags: () => void;
	onOpenTagFilter: (open: boolean) => void;
	onPageSizeChange: (pageSize: number) => void;
	onQueryChange: (query: string) => void;
	onReload: () => void;
	onSearchQueryChange: (query: string) => void;
	onSelectedTagIdsChange: (tagIds: number[]) => void;
	onTextureTypeChange: (type: WardrobeTextureTypeFilter) => void;
	onTextureSelect: (texture: MinecraftWardrobeTextureMetadata) => void;
	onUpload: () => void;
	openUploadDialog: () => void;
	pageSize: number;
	query: string;
	searchBusy: boolean;
	selectedTags: MinecraftTextureTagInfo[];
	tagFilterOpen: boolean;
	tagLoading: boolean;
	tagSearchMethod: TextureTagSearchMethod;
	tags: MinecraftTextureTagInfo[];
	textureList: {
		currentPage: number;
		goNext: () => void;
		goPrevious: () => void;
		items: MinecraftWardrobeTextureMetadata[];
		nextPageDisabled: boolean;
		prevPageDisabled: boolean;
		total: number;
		totalPages: number;
	};
	previewTextureId: number | null;
	uploading: boolean;
}) {
	const { t } = useTranslation();
	const textures = textureList.items;
	const textureTotal = textureList.total;

	return (
		<section className="min-w-0 self-start overflow-hidden rounded-lg border border-border/70 bg-card shadow-xs">
			<div className="flex flex-wrap items-center gap-2 border-b border-border/70 bg-muted/35 p-3">
				<div className="relative min-w-40 flex-1">
					<Icon
						name={searchBusy ? "Spinner" : "MagnifyingGlass"}
						aria-hidden="true"
						data-testid={
							searchBusy ? "wardrobe-search-spinner" : "wardrobe-search-icon"
						}
						className={cn(
							"absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground",
							searchBusy && "animate-spin text-emerald-500",
						)}
					/>
					<Input
						value={query}
						placeholder={t("wardrobe.searchPlaceholder")}
						className="pl-8"
						onChange={(event) => onQueryChange(event.currentTarget.value)}
					/>
				</div>
				<TextureTagFilterPopover
					open={tagFilterOpen}
					selectedIds={draftTagIds}
					selectedTags={selectedTags}
					searchMethod={tagSearchMethod}
					hasMore={hasMoreTags}
					loading={tagLoading}
					tags={tags}
					textureType={textureTypeFilter}
					testId="wardrobe-tag-filter-popover"
					onClear={onClearTagFilter}
					onLoadMore={onLoadMoreTags}
					onOpenChange={onOpenTagFilter}
					onSearchQueryChange={onSearchQueryChange}
					onSearchMethodChange={onChangeTagSearchMethod}
					onSelectedIdsChange={onSelectedTagIdsChange}
					onTextureTypeChange={onTextureTypeChange}
				/>
				<Button
					type="button"
					variant="outline"
					size="sm"
					className="shrink-0"
					onClick={onReload}
					disabled={loading || uploading}
				>
					{loading ? t("common.loading") : t("common.refresh")}
				</Button>
				<Button
					type="button"
					size="sm"
					className="shrink-0"
					onClick={onUpload}
					disabled={uploading}
				>
					{t("wardrobe.uploadTab")}
				</Button>
			</div>

			<div className="max-h-[min(42rem,calc(100dvh-18rem))] min-h-[24rem] overflow-y-auto p-3">
				{loading ? (
					<div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3 2xl:grid-cols-4">
						{Array.from(
							{ length: 6 },
							(_, index) => `wardrobe-skeleton-${index}`,
						).map((key) => (
							<Skeleton key={key} className="h-52 rounded-lg" />
						))}
					</div>
				) : textures.length === 0 ? (
					<WardrobeEmptyState
						title={t("wardrobe.emptyTitle")}
						description={
							textures.length === 0
								? t("wardrobe.emptyDescription")
								: t("wardrobe.noSearchResults")
						}
						action={
							<Button
								type="button"
								variant="outline"
								onClick={openUploadDialog}
							>
								{t("wardrobe.uploadTab")}
							</Button>
						}
					/>
				) : (
					<div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3 2xl:grid-cols-4">
						{textures.map((texture) => (
							<WardrobeTextureCard
								key={texture.id}
								active={previewTextureId === texture.id}
								texture={texture}
								date={<DateTimeText value={texture.created_at} />}
								onBind={() => onBindTexture(texture)}
								onDelete={() => onDeleteTexture(texture)}
								onEdit={() => onEditTexture(texture)}
								onSelect={() => onTextureSelect(texture)}
							/>
						))}
					</div>
				)}
			</div>
			<ListPagination
				currentPage={textureList.currentPage}
				nextDisabled={textureList.nextPageDisabled}
				onNext={textureList.goNext}
				onPageSizeChange={onPageSizeChange}
				onPrevious={textureList.goPrevious}
				pageSize={pageSize}
				pageSizeOptions={WARDROBE_PAGE_SIZE_OPTIONS}
				prevDisabled={textureList.prevPageDisabled}
				total={textureTotal}
				totalPages={textureList.totalPages}
			/>
		</section>
	);
}

function WardrobeEmptyState({
	action,
	description,
	title,
}: {
	action?: ReactNode;
	description: string;
	title: string;
}) {
	return (
		<div className="grid min-h-72 place-items-center px-4 py-12 text-center">
			<div className="max-w-sm">
				<div className="text-sm font-semibold">{title}</div>
				<p className="mt-2 text-sm leading-6 text-muted-foreground">
					{description}
				</p>
				{action ? (
					<div className="mt-4 flex justify-center">{action}</div>
				) : null}
			</div>
		</div>
	);
}
