import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { FilterToolbar } from "@/components/common/FilterToolbar";
import { ListPagination } from "@/components/common/ListPagination";
import { PublicEntryShell } from "@/components/layout/PublicEntryShell";
import { PublicFooter } from "@/components/layout/PublicFooter";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";
import { PublicHeaderActions } from "@/components/yggdrasil/PublicHeaderActions";
import { TextureTagFilterPanel } from "@/components/yggdrasil/TextureTagFilterPanel";
import { usePageTitle } from "@/hooks/usePageTitle";
import { usePublicSession } from "@/hooks/usePublicSession";
import { PublicTextureCard } from "./PublicTextureCard";
import { TextureLibraryDisabledPanel } from "./TextureLibraryDisabledPanel";
import { usePublicTextureLibraryController } from "./usePublicTextureLibraryController";

const LIBRARY_PAGE_SIZE_OPTIONS = [12, 24] as const;
const DEFAULT_LIBRARY_PAGE_SIZE = 12;

export default function PublicTextureLibraryPage() {
	const { t } = useTranslation();
	const { isAuthenticated, logout, user } = usePublicSession();
	const controller = usePublicTextureLibraryController(
		DEFAULT_LIBRARY_PAGE_SIZE,
	);

	usePageTitle(t("library.title"));

	useEffect(() => {
		window.scrollTo({ top: 0, left: 0, behavior: "auto" });
	}, []);

	const {
		changePageSize,
		changeTagSearchMethod,
		clearFilters,
		currentPage,
		hasMoreTags,
		list,
		loading,
		pageSize,
		query,
		searchBusy,
		searchTags,
		selectedTags,
		serverName,
		setDraftTagIds,
		setQuery,
		setTagFilterOpen,
		setTextureType,
		tagFilterOpen,
		tagLoading,
		tagSearchMethod,
		textureLibraryEnabled,
		textures,
		total,
		totalPages,
	} = controller;
	const { branding, draftTagIds, loadMoreTags, tags, textureType } = controller;

	return (
		<PublicEntryShell
			branding={branding}
			title={serverName}
			variant="home"
			hideLanguageOnMobile
			hidePreferenceControls={isAuthenticated && Boolean(user)}
			headerActions={
				<PublicHeaderActions
					isAuthenticated={isAuthenticated}
					user={user}
					onLogout={() => void logout()}
				/>
			}
			footer={<PublicFooter showBanner={false} />}
		>
			<main className="relative z-10 min-w-0 flex-1">
				<div className="mx-auto grid w-full max-w-[92rem] gap-5 px-4 pt-6 pb-10 sm:px-8 lg:px-12">
					<header className="min-w-0">
						<h1 className="text-3xl font-semibold tracking-normal text-foreground sm:text-4xl">
							{t("library.title")}
						</h1>
						<p className="mt-3 max-w-2xl text-sm leading-6 text-muted-foreground sm:text-base">
							{t("library.description")}
						</p>
					</header>

					{textureLibraryEnabled ? null : <TextureLibraryDisabledPanel />}

					{textureLibraryEnabled ? (
						<section className="min-w-0 overflow-hidden rounded-2xl bg-card">
							<div className="border-b border-border/70 bg-muted/35 p-3">
								<FilterToolbar
									activeFilterCount={
										selectedTags.length + (textureType !== "all" ? 1 : 0)
									}
									open={tagFilterOpen}
									onOpenChange={setTagFilterOpen}
									onResetFilters={clearFilters}
									search={{
										value: query,
										onChange: setQuery,
										placeholder: t("library.searchPlaceholder"),
										busy: searchBusy,
									}}
									contentClassName="flex max-h-[min(34rem,calc(100dvh-2rem))] w-[min(22rem,calc(100vw-2rem))] flex-col gap-2 overflow-hidden"
									contentTestId="library-tag-filter-popover"
									actions={
										<Button
											type="button"
											variant="outline"
											size="sm"
											className="shrink-0"
											disabled={loading}
											onClick={() => void list.reload()}
										>
											{loading ? t("common.loading") : t("common.refresh")}
										</Button>
									}
								>
									<TextureTagFilterPanel
										hasMore={hasMoreTags}
										loading={tagLoading}
										searchMethod={tagSearchMethod}
										selectedIds={draftTagIds}
										selectedTags={selectedTags}
										tags={tags}
										textureType={textureType}
										onLoadMore={loadMoreTags}
										onSearchMethodChange={changeTagSearchMethod}
										onSearchQueryChange={searchTags}
										onSelectedIdsChange={setDraftTagIds}
										onTextureTypeChange={setTextureType}
									/>
								</FilterToolbar>
							</div>

							<div className="min-h-[24rem] p-3">
								{loading ? (
									<div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4">
										{Array.from(
											{ length: 8 },
											(_, index) => `texture-library-skeleton-${index}`,
										).map((key) => (
											<Skeleton key={key} className="h-56 rounded-xl" />
										))}
									</div>
								) : textures.length === 0 ? (
									<div className="grid min-h-[24rem] place-items-center rounded-xl bg-secondary/40 px-4 text-center">
										<div className="max-w-md">
											<h2 className="text-lg font-semibold tracking-normal">
												{t("library.emptyTitle")}
											</h2>
											<p className="mt-2 text-sm leading-6 text-muted-foreground">
												{t("library.emptyDescription")}
											</p>
										</div>
									</div>
								) : (
									<div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4">
										{textures.map((texture) => (
											<PublicTextureCard key={texture.id} texture={texture} />
										))}
									</div>
								)}
							</div>

							<ListPagination
								currentPage={currentPage}
								nextDisabled={list.nextPageDisabled}
								onNext={list.goNext}
								onPageSizeChange={changePageSize}
								onPrevious={list.goPrevious}
								pageSize={pageSize}
								pageSizeOptions={LIBRARY_PAGE_SIZE_OPTIONS}
								prevDisabled={list.prevPageDisabled}
								total={total}
								totalPages={totalPages}
							/>
						</section>
					) : null}
				</div>
			</main>
		</PublicEntryShell>
	);
}
