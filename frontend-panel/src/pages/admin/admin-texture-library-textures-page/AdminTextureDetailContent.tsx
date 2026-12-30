import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useNavigate } from "react-router-dom";
import { ADMIN_TABLE_MONO_TEXT_CLASS } from "@/components/common/AdminTable";
import { DateTimeText } from "@/components/common/DateTimeText";
import { RefreshButton } from "@/components/common/RefreshButton";
import { UserIdentity } from "@/components/common/UserIdentity";
import { AdminDetailPageShell } from "@/components/layout/AdminDetailPageShell";
import { AdminReveal } from "@/components/layout/AdminReveal";
import { AdminSurface } from "@/components/layout/AdminSurface";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { Skeleton } from "@/components/ui/skeleton";
import { MinecraftPreviewPanel } from "@/components/yggdrasil/MinecraftPreviewPanel";
import { TextureTagChips } from "@/components/yggdrasil/TextureTagList";
import { formatBytes } from "@/lib/numberUnit";
import { cn } from "@/lib/utils";
import { adminReturnPathGuards, useAdminReturnTo } from "@/router/returnTo";
import { adminPaths } from "@/router/routePaths";
import type { LibraryTexture } from "./libraryTextureView";
import { LibraryStatusBadge, textureDisplayName } from "./libraryTextureView";

export function AdminTextureDetailContent({
	loading,
	onApprove,
	onDelete,
	onRefresh,
	onReject,
	onUnpublish,
	submitting,
	texture,
	validTextureId,
}: {
	loading: boolean;
	onApprove: (texture: LibraryTexture) => void;
	onDelete: (texture: LibraryTexture) => void;
	onRefresh: () => void;
	onReject: (texture: LibraryTexture) => void;
	onUnpublish: (texture: LibraryTexture) => void;
	submitting: boolean;
	texture: LibraryTexture | null;
	validTextureId: number | null;
}) {
	const { t } = useTranslation();
	const navigate = useNavigate();
	const { backPath, returnPathname } = useAdminReturnTo({
		allowPath: adminReturnPathGuards.textureDetail,
		fallback: adminPaths.textureLibrary,
	});
	const backLabel =
		returnPathname && returnPathname !== adminPaths.textureLibrary
			? t("admin.textureLibraryDetailPage.backToPrevious")
			: t("admin.textureLibraryDetailPage.backToLibrary");

	if (!validTextureId) {
		return (
			<AdminSurface>
				<div className="space-y-2">
					<h1 className="text-lg font-semibold">
						{t("admin.textureLibraryDetailPage.title")}
					</h1>
					<p className="text-sm text-muted-foreground">
						{t("admin.textureLibraryDetailPage.invalidId")}
					</p>
				</div>
			</AdminSurface>
		);
	}

	const currentTexture = texture?.id === validTextureId ? texture : null;
	// Review decisions are issued against the texture's current review round;
	// a texture that never joined the library has no round to act on.
	const hasReviewRound = currentTexture?.library_round_id != null;
	const canApprove =
		currentTexture != null &&
		currentTexture.library_status === "pending_review" &&
		hasReviewRound;
	const canUnpublish =
		currentTexture?.library_status === "published" && hasReviewRound;

	return (
		<AdminDetailPageShell
			backLabel={backLabel}
			title={
				currentTexture
					? textureDisplayName(currentTexture)
					: t("admin.textureLibraryDetailPage.title")
			}
			description={t("admin.textureLibraryDetailPage.description")}
			onBack={() => void navigate(backPath)}
			actions={<RefreshButton loading={loading} onClick={onRefresh} />}
		>
			{loading && !currentTexture ? (
				<div className="grid items-start gap-5 xl:grid-cols-[minmax(0,1fr)_minmax(22rem,0.72fr)]">
					<Skeleton className="h-[34rem] rounded-lg" />
					<Skeleton className="h-[34rem] rounded-lg" />
				</div>
			) : !currentTexture ? (
				<AdminSurface>
					<div className="space-y-2">
						<h2 className="text-lg font-semibold">
							{t("admin.textureLibraryDetailPage.notFoundTitle")}
						</h2>
						<p className="text-sm text-muted-foreground">
							{t("admin.textureLibraryDetailPage.notFoundDescription")}
						</p>
					</div>
				</AdminSurface>
			) : (
				<div className="grid items-start gap-5 xl:grid-cols-[minmax(0,1fr)_minmax(22rem,0.72fr)]">
					<AdminReveal className="min-w-0">
						<AdminSurface padded={false} className="min-w-0 overflow-hidden">
							<div className="grid gap-5 p-4 sm:p-5">
								<TextureRecordSection texture={currentTexture} />
								<TextureReviewSection texture={currentTexture} />
							</div>
						</AdminSurface>
					</AdminReveal>

					<AdminReveal
						as="aside"
						className="grid min-w-0 max-w-full gap-3 xl:sticky xl:top-6 xl:self-start"
						delay={75}
					>
						<MinecraftPreviewPanel
							label={t("admin.textureLibraryDetailPage.preview")}
							playerName={previewDescriptor(t, currentTexture)}
							skinUrl={
								currentTexture.texture_type === "skin"
									? currentTexture.url
									: null
							}
							capeUrl={
								currentTexture.texture_type === "cape"
									? currentTexture.url
									: null
							}
							model={currentTexture.texture_model}
							emptyTitle={t("profiles.previewEmptyTitle")}
							emptyDescription={t("profiles.previewEmptyDescription")}
							failedTitle={t("profiles.previewFailedTitle")}
							failedDescription={t("profiles.previewFailedDescription")}
							noSkinLabel={t("profiles.noSkinTexture")}
							frameClassName="h-[34rem]"
							skeletonClassName="h-[38rem]"
						/>
						<TextureReviewActions
							canApprove={canApprove}
							canUnpublish={canUnpublish}
							submitting={submitting}
							texture={currentTexture}
							onApprove={onApprove}
							onDelete={onDelete}
							onReject={onReject}
							onUnpublish={onUnpublish}
						/>
					</AdminReveal>
				</div>
			)}
		</AdminDetailPageShell>
	);
}

function TextureRecordSection({ texture }: { texture: LibraryTexture }) {
	const { t } = useTranslation();
	return (
		<section className="grid gap-3">
			<div>
				<h3 className="text-base font-semibold text-foreground">
					{t("admin.textureLibraryDetailPage.recordTitle")}
				</h3>
				<p className="mt-1 text-sm leading-6 text-muted-foreground">
					{t("admin.textureLibraryDetailPage.recordDescription")}
				</p>
			</div>
			<div className="grid min-w-0 gap-3 md:grid-cols-2 xl:grid-cols-3">
				<TextureUploaderTile texture={texture} />
				<TextureInfoTile
					label={t("admin.textureLibraryDetailPage.textureId")}
					value={`#${texture.id}`}
					mono
				/>
				{texture.name && texture.name !== textureDisplayName(texture) ? (
					<TextureInfoTile
						label={t("admin.textureLibraryDetailPage.textureName")}
						value={texture.name}
					/>
				) : null}
				<TextureInfoTile
					label={t("admin.textureLibraryTexturesPage.typeLabel")}
					value={t(`wardrobe.type.${texture.texture_type}`)}
				/>
				{texture.texture_type === "skin" ? (
					<TextureInfoTile
						label={t("admin.minecraftProfilesPage.model")}
						value={modelLabel(t, texture)}
					/>
				) : null}
				<TextureInfoTile
					label={t("admin.textureLibraryDetailPage.hash")}
					value={texture.hash}
					mono
				/>
				<TextureInfoTile
					label={t("admin.textureLibraryDetailPage.dimensions")}
					value={`${texture.width}x${texture.height}`}
				/>
				<TextureInfoTile
					label={t("admin.textureLibraryDetailPage.fileSize")}
					value={formatBytes(texture.file_size)}
				/>
				<TextureInfoTile
					label={t("admin.textureLibraryDetailPage.mimeType")}
					value={texture.mime_type}
				/>
				<TextureInfoTile
					label={t("admin.textureLibraryDetailPage.createdAt")}
					value={<DateTimeText value={texture.created_at} />}
				/>
				<TextureInfoTile
					label={t("admin.textureLibraryDetailPage.updatedAt")}
					value={<DateTimeText value={texture.updated_at} />}
				/>
			</div>
			<div className="grid gap-1.5">
				<div className="text-xs font-medium text-muted-foreground">
					{t("admin.textureLibraryDetailPage.tags")}
				</div>
				{texture.tags.length > 0 ? (
					<TextureTagChips tags={texture.tags} />
				) : (
					<div className="text-sm text-muted-foreground">
						{t("admin.textureLibraryDetailPage.noTags")}
					</div>
				)}
			</div>
		</section>
	);
}

function TextureUploaderTile({ texture }: { texture: LibraryTexture }) {
	const { t } = useTranslation();
	const uploader = texture.uploader;

	return (
		<div className="min-w-0 rounded-lg bg-secondary/40 p-3">
			<p className="text-xs uppercase tracking-wide text-muted-foreground">
				{t("admin.textureLibraryDetailPage.uploader")}
			</p>
			<UserIdentity
				avatar={uploader?.avatar}
				id={uploader?.id}
				name={uploader?.name}
				username={uploader?.username}
				fallbackLabel={t("admin.textureLibraryTexturesPage.unknownUploader")}
				className="mt-2 gap-3"
			/>
		</div>
	);
}

function TextureReviewSection({ texture }: { texture: LibraryTexture }) {
	const { t } = useTranslation();
	return (
		<section className="grid gap-3">
			<div>
				<h3 className="text-base font-semibold text-foreground">
					{t("admin.textureLibraryDetailPage.reviewTitle")}
				</h3>
				<p className="mt-1 text-sm leading-6 text-muted-foreground">
					{t("admin.textureLibraryDetailPage.reviewDescription")}
				</p>
			</div>
			<div className="grid min-w-0 gap-3 md:grid-cols-3">
				<TextureInfoTile
					label={t("admin.textureLibraryTexturesPage.status")}
					value={<LibraryStatusBadge status={texture.library_status} />}
				/>
				<TextureInfoTile
					label={t("admin.textureLibraryTexturesPage.submittedAt")}
					value={<DateTimeText value={texture.library_submitted_at} />}
				/>
				<TextureInfoTile
					label={t("admin.textureLibraryTexturesPage.reviewedAt")}
					value={<DateTimeText value={texture.library_reviewed_at} />}
				/>
			</div>
			<div className="rounded-lg bg-secondary/40 p-3">
				<div className="text-xs font-medium text-muted-foreground">
					{t("admin.textureLibraryTexturesPage.reviewNote")}
				</div>
				<div className="mt-2 text-sm leading-6">
					{texture.library_review_note?.trim() || "-"}
				</div>
			</div>
		</section>
	);
}

function TextureReviewActions({
	canApprove,
	canUnpublish,
	onApprove,
	onDelete,
	onReject,
	onUnpublish,
	submitting,
	texture,
}: {
	canApprove: boolean;
	canUnpublish: boolean;
	onApprove: (texture: LibraryTexture) => void;
	onDelete: (texture: LibraryTexture) => void;
	onReject: (texture: LibraryTexture) => void;
	onUnpublish: (texture: LibraryTexture) => void;
	submitting: boolean;
	texture: LibraryTexture;
}) {
	const { t } = useTranslation();
	return (
		<div className="grid gap-3 rounded-xl bg-secondary/40 p-4">
			<div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-end">
				<Button
					type="button"
					variant="outline"
					disabled={!canApprove || submitting}
					onClick={() => onApprove(texture)}
				>
					{t("admin.textureLibraryTexturesPage.approveAction")}
				</Button>
				<Button
					type="button"
					variant="destructive"
					disabled={!canApprove || submitting}
					onClick={() => onReject(texture)}
				>
					{t("admin.textureLibraryTexturesPage.rejectAction")}
				</Button>
				<Button
					type="button"
					variant="outline"
					disabled={!canUnpublish || submitting}
					onClick={() => onUnpublish(texture)}
				>
					{t("admin.textureLibraryTexturesPage.unpublishAction")}
				</Button>
				<Button
					type="button"
					variant="destructive"
					disabled={submitting}
					onClick={() => onDelete(texture)}
				>
					<Icon name="Trash" className="size-4" />
					{t("common.delete")}
				</Button>
			</div>
		</div>
	);
}

function modelLabel(
	t: ReturnType<typeof useTranslation>["t"],
	texture: LibraryTexture,
) {
	return t(
		texture.texture_model === "slim"
			? "admin.minecraftProfilePage.modelSlim"
			: "admin.minecraftProfilePage.modelDefault",
	);
}

function previewDescriptor(
	t: ReturnType<typeof useTranslation>["t"],
	texture: LibraryTexture,
) {
	const parts = [`#${texture.id}`, t(`wardrobe.type.${texture.texture_type}`)];
	if (texture.texture_type === "skin") {
		parts.push(modelLabel(t, texture));
	}
	return parts.join(" · ");
}

function TextureInfoTile({
	label,
	mono,
	value,
}: {
	label: string;
	mono?: boolean;
	value: ReactNode;
}) {
	return (
		<div className="min-w-0 rounded-lg bg-secondary/40 p-3">
			<p className="text-xs uppercase tracking-wide text-muted-foreground">
				{label}
			</p>
			<div
				className={cn(
					"mt-2 min-w-0 break-words text-sm font-medium text-foreground",
					mono && ADMIN_TABLE_MONO_TEXT_CLASS,
				)}
			>
				{value}
			</div>
		</div>
	);
}
