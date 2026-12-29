import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router-dom";
import { TextureLibrarySectionNav } from "@/components/admin/TextureLibrarySectionNav";
import { AdminTableList } from "@/components/common/AdminTableList";
import { FilterToolbar } from "@/components/common/FilterToolbar";
import { ListPagination } from "@/components/common/ListPagination";
import { RefreshButton } from "@/components/common/RefreshButton";
import { AdminPageHeader } from "@/components/layout/AdminPageHeader";
import { AppPageShell } from "@/components/layout/AppPageShell";
import { Icon } from "@/components/ui/icon";
import {
	Select,
	SelectContent,
	SelectItem,
	SelectTrigger,
	SelectValue,
} from "@/components/ui/select";
import { usePageTitle } from "@/hooks/usePageTitle";
import { adminTextureLibraryPath } from "@/router/routePaths";
import type {
	MinecraftTextureLibraryStatus,
	MinecraftTextureType,
} from "@/types/api";
import { AdminTextureDetailContent } from "./AdminTextureDetailContent";
import {
	ALL_VALUE,
	type FilterValue,
	libraryStatusOptions,
	type PublishedFilter,
	TEXTURE_PAGE_SIZE_OPTIONS,
	type TexturePageMode,
} from "./libraryTextureView";
import { TextureDeleteDialog } from "./TextureDeleteDialog";
import { TextureReviewDialog } from "./TextureReviewDialog";
import { TextureTableHeader, TextureTableRow } from "./TextureTexturesTable";
import { useTextureLibraryTexturesController } from "./useTextureLibraryTexturesController";

export default function AdminTextureLibraryTexturesPage({
	mode,
}: {
	mode: TexturePageMode;
}) {
	const { t } = useTranslation();
	const controller = useTextureLibraryTexturesController(mode);
	const navigate = useNavigate();
	const {
		activeFilterCount,
		closeDeleteDialog,
		closeReviewDialog,
		confirmDeleteTexture,
		currentPage,
		deleteDialog,
		detailLoading,
		detailMode,
		detailTexture,
		resolveReviewTexture,
		filtered,
		filters,
		list,
		loadDetailTexture,
		openReviewDialog,
		resetFilters,
		reviewDialog,
		reviewNote,
		setDeleteDialog,
		setFilters,
		setReviewNote,
		submitReviewAction,
		submittingTextureId,
		textureId,
		totalPages,
	} = controller;
	const { keyword, libraryStatus, pageSize, published, textureType } = filters;

	usePageTitle(
		detailMode
			? (detailTexture?.name ?? t("admin.textureLibraryDetailPage.title"))
			: mode === "reviews"
				? t("admin.textureLibraryReviewPage.title")
				: t("admin.textureLibraryTexturesPage.title"),
	);

	const pagination = useMemo(
		() => (
			<ListPagination
				total={list.total}
				currentPage={currentPage}
				totalPages={totalPages}
				pageSize={pageSize}
				pageSizeOptions={TEXTURE_PAGE_SIZE_OPTIONS}
				prevDisabled={list.prevPageDisabled}
				nextDisabled={list.nextPageDisabled}
				onPrevious={list.goPrevious}
				onNext={list.goNext}
				onPageSizeChange={(next) => {
					setFilters({ pageSize: next });
				}}
			/>
		),
		[
			currentPage,
			list.goNext,
			list.goPrevious,
			list.nextPageDisabled,
			list.prevPageDisabled,
			list.total,
			pageSize,
			setFilters,
			totalPages,
		],
	);

	if (detailMode) {
		return (
			<AppPageShell>
				<AdminTextureDetailContent
					loading={detailLoading}
					submitting={submittingTextureId === detailTexture?.id}
					texture={detailTexture}
					validTextureId={textureId}
					onApprove={(texture) => openReviewDialog("approve", texture)}
					onDelete={(texture) => setDeleteDialog({ texture })}
					onReject={(texture) => openReviewDialog("reject", texture)}
					onRefresh={() => void loadDetailTexture()}
					onUnpublish={(texture) => openReviewDialog("unpublish", texture)}
				/>
				<TextureReviewDialog
					open={reviewDialog !== null}
					reviewDialog={reviewDialog}
					reviewNote={reviewNote}
					resolveTexture={resolveReviewTexture}
					submitting={submittingTextureId !== null}
					onClose={closeReviewDialog}
					onNoteChange={setReviewNote}
					onSubmit={submitReviewAction}
				/>
				<TextureDeleteDialog
					open={deleteDialog !== null}
					deleteDialog={deleteDialog}
					submitting={submittingTextureId !== null}
					onClose={closeDeleteDialog}
					onConfirm={confirmDeleteTexture}
				/>
			</AppPageShell>
		);
	}

	return (
		<AppPageShell>
			<AdminPageHeader
				title={
					mode === "reviews"
						? t("admin.textureLibraryReviewPage.title")
						: t("admin.textureLibraryTexturesPage.title")
				}
				description={
					mode === "reviews"
						? t("admin.textureLibraryReviewPage.description")
						: t("admin.textureLibraryTexturesPage.description")
				}
				actions={
					<>
						<TextureLibrarySectionNav
							active={mode === "reviews" ? "reviews" : "textures"}
						/>
						<RefreshButton
							loading={list.loading}
							onClick={() => void list.reload()}
						/>
					</>
				}
			/>

			<AdminTableList
				columns={7}
				emptyIcon={<Icon name="Images" className="size-5" />}
				emptyTitle={t("admin.textureLibraryTexturesPage.emptyTitle")}
				emptyDescription={t(
					"admin.textureLibraryTexturesPage.emptyDescription",
				)}
				filtered={filtered}
				filteredEmptyTitle={t(
					"admin.textureLibraryTexturesPage.filteredEmptyTitle",
				)}
				filteredEmptyDescription={t(
					"admin.textureLibraryTexturesPage.filteredEmptyDescription",
				)}
				headerRow={<TextureTableHeader />}
				items={list.items}
				loading={list.loading}
				pagination={pagination}
				renderRow={(texture) => (
					<TextureTableRow
						key={texture.id}
						loading={submittingTextureId === texture.id}
						texture={texture}
						onOpen={() => navigate(adminTextureLibraryPath(texture.id))}
						onApprove={() => openReviewDialog("approve", texture)}
						onDelete={() => setDeleteDialog({ texture })}
						onReject={() => openReviewDialog("reject", texture)}
						onUnpublish={() => openReviewDialog("unpublish", texture)}
					/>
				)}
				rows={8}
				toolbar={
					<FilterToolbar
						activeFilterCount={activeFilterCount}
						onResetFilters={resetFilters}
						search={{
							value: keyword,
							onChange: (value) => setFilters({ keyword: value }),
							placeholder: t(
								"admin.textureLibraryTexturesPage.searchPlaceholder",
							),
						}}
					>
						<div className="grid gap-1.5">
							<div className="text-xs font-medium text-muted-foreground">
								{t("admin.textureLibraryTexturesPage.typeLabel")}
							</div>
							<TextureSelect
								ariaLabel={t("admin.textureLibraryTexturesPage.typeLabel")}
								value={textureType}
								options={[
									{
										label: t("admin.textureLibraryTexturesPage.allTypes"),
										value: ALL_VALUE,
									},
									{ label: t("wardrobe.type.skin"), value: "skin" },
									{ label: t("wardrobe.type.cape"), value: "cape" },
								]}
								onChange={(value) =>
									setFilters({
										textureType: value as FilterValue<MinecraftTextureType>,
									})
								}
							/>
						</div>
						<div className="grid gap-1.5">
							<div className="text-xs font-medium text-muted-foreground">
								{t("admin.textureLibraryTexturesPage.statusLabel")}
							</div>
							<TextureSelect
								ariaLabel={t("admin.textureLibraryTexturesPage.statusLabel")}
								value={libraryStatus}
								options={[
									{
										label: t("admin.textureLibraryTexturesPage.allStatuses"),
										value: ALL_VALUE,
									},
									...libraryStatusOptions(t),
								]}
								onChange={(value) =>
									setFilters({
										libraryStatus:
											value as FilterValue<MinecraftTextureLibraryStatus>,
									})
								}
							/>
						</div>
						<div className="grid gap-1.5">
							<div className="text-xs font-medium text-muted-foreground">
								{t("admin.textureLibraryTexturesPage.publishedLabel")}
							</div>
							<TextureSelect
								ariaLabel={t("admin.textureLibraryTexturesPage.publishedLabel")}
								value={published}
								options={[
									{
										label: t("admin.textureLibraryTexturesPage.allPublished"),
										value: ALL_VALUE,
									},
									{
										label: t("admin.textureLibraryTexturesPage.publishedOnly"),
										value: "published",
									},
									{
										label: t("admin.textureLibraryTexturesPage.notPublished"),
										value: "not_published",
									},
								]}
								onChange={(value) =>
									setFilters({
										published: value as PublishedFilter,
									})
								}
							/>
						</div>
					</FilterToolbar>
				}
			/>

			<TextureReviewDialog
				open={reviewDialog !== null}
				reviewDialog={reviewDialog}
				reviewNote={reviewNote}
				resolveTexture={resolveReviewTexture}
				submitting={submittingTextureId !== null}
				onClose={closeReviewDialog}
				onNoteChange={setReviewNote}
				onSubmit={submitReviewAction}
			/>
			<TextureDeleteDialog
				open={deleteDialog !== null}
				deleteDialog={deleteDialog}
				submitting={submittingTextureId !== null}
				onClose={closeDeleteDialog}
				onConfirm={confirmDeleteTexture}
			/>
		</AppPageShell>
	);
}

export function TextureSelect({
	ariaLabel,
	onChange,
	options,
	value,
}: {
	ariaLabel: string;
	onChange: (value: string) => void;
	options: ReadonlyArray<{ label: string; value: string }>;
	value: string;
}) {
	return (
		<Select
			items={options}
			value={value}
			onValueChange={(nextValue) => {
				if (nextValue) onChange(nextValue);
			}}
		>
			<SelectTrigger width="full" aria-label={ariaLabel}>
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
	);
}
