import { useTranslation } from "react-i18next";
import type { MinecraftProfilesPageController } from "@/components/account/profiles-page/useMinecraftProfilesPageController";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { Skeleton } from "@/components/ui/skeleton";
import { CopyField } from "@/components/yggdrasil/CopyField";
import { MinecraftPreviewPanel } from "@/components/yggdrasil/MinecraftPreviewPanel";
import type {
	MinecraftTextureMetadata,
	MinecraftTextureType,
} from "@/types/api";

export function ProfilePreviewPanel({
	controller,
}: {
	controller: MinecraftProfilesPageController;
}) {
	const { t } = useTranslation();
	const {
		capeTexture,
		deletingProfile,
		dispatch,
		onOpenRenameDialog,
		profilesLoading,
		selectedProfile,
		skinTexture,
		texturesLoading,
	} = controller;

	if (profilesLoading && !selectedProfile) {
		return (
			<aside className="min-w-0 self-start">
				<section
					className="overflow-hidden rounded-2xl bg-card p-5"
					role="status"
				>
					<span className="sr-only">
						{t("profiles.textureMetadataLoading")}
					</span>
					<Skeleton className="h-[22rem] w-full rounded-xl" />
					<div className="mt-4 grid gap-2">
						<Skeleton className="h-6 w-36" />
						<Skeleton className="h-4 w-64 max-w-full" />
					</div>
				</section>
			</aside>
		);
	}

	if (!selectedProfile) {
		return (
			<aside className="min-w-0 self-start">
				<section className="grid min-h-[26rem] place-items-center rounded-2xl bg-card/70 p-6 text-center">
					<div className="max-w-xs">
						<div className="mx-auto grid size-12 place-items-center rounded-2xl bg-primary-soft text-primary">
							<Icon name="User" className="size-6" />
						</div>
						<div className="mt-4 text-base font-semibold text-foreground">
							{t("profiles.previewEmptyTitle")}
						</div>
						<p className="mt-1.5 text-sm leading-6 text-muted-foreground">
							{t("profiles.previewEmptyDescription")}
						</p>
					</div>
				</section>
			</aside>
		);
	}

	return (
		<aside className="min-w-0 self-start lg:sticky lg:top-20">
			<section className="overflow-hidden rounded-2xl bg-card">
				<MinecraftPreviewPanel
					label={t("profiles.previewPanelTitle")}
					playerName={selectedProfile.name}
					skinUrl={skinTexture?.url ?? null}
					capeUrl={capeTexture?.url ?? null}
					emptyTitle={t("profiles.previewEmptyTitle")}
					emptyDescription={t("profiles.previewEmptyDescription")}
					failedTitle={t("profiles.previewFailedTitle")}
					failedDescription={t("profiles.previewFailedDescription")}
					noSkinLabel={t("profiles.noSkinTexture")}
					className="w-full rounded-none bg-transparent"
					frameClassName="h-[22rem] sm:h-[26rem]"
				/>

				<div className="grid gap-4 border-t border-border/60 p-5">
					<div className="flex flex-wrap items-start justify-between gap-3">
						<div className="min-w-0">
							<p className="text-[11px] font-semibold tracking-[0.14em] text-muted-foreground uppercase">
								{t("account.overview.identityType")}
							</p>
							<h2 className="mt-1 truncate text-2xl font-semibold tracking-normal text-foreground">
								{selectedProfile.name}
							</h2>
						</div>
						<div className="flex flex-wrap gap-2">
							<Button
								type="button"
								variant="outline"
								size="sm"
								className="rounded-lg"
								onClick={() =>
									dispatch({ type: "textureManageDialogOpen", value: true })
								}
							>
								<Icon name="TShirt" className="size-4" />
								{t("profiles.manageTexturesAction")}
							</Button>
							<Button
								type="button"
								variant="outline"
								size="sm"
								className="rounded-lg"
								onClick={() => onOpenRenameDialog(selectedProfile)}
							>
								<Icon name="PencilSimple" className="size-4" />
								{t("profiles.renameShortAction")}
							</Button>
						</div>
					</div>

					<CopyField
						label={t("profiles.uuid")}
						value={selectedProfile.id}
						compact
					/>

					<div className="grid gap-2 sm:grid-cols-2">
						<TextureSlotSummary
							type="skin"
							texture={skinTexture}
							loading={texturesLoading}
						/>
						<TextureSlotSummary
							type="cape"
							texture={capeTexture}
							loading={texturesLoading}
						/>
					</div>

					<div className="rounded-xl bg-destructive/8 p-3.5">
						<div className="text-sm font-semibold text-destructive">
							{t("profiles.dangerZoneTitle")}
						</div>
						<p className="mt-1 text-xs leading-5 text-muted-foreground">
							{t("profiles.dangerZoneDescription")}
						</p>
						<Button
							type="button"
							variant="ghost"
							size="sm"
							data-testid={`profile-delete-action-${selectedProfile.id}`}
							className="mt-3 rounded-lg text-destructive hover:bg-destructive/10"
							disabled={deletingProfile}
							onClick={() =>
								dispatch({ type: "deleteProfileDialogOpen", value: true })
							}
						>
							<Icon name="Trash" className="size-4" />
							{t("profiles.deleteProfileAction")}
						</Button>
					</div>
				</div>
			</section>
		</aside>
	);
}

function TextureSlotSummary({
	loading,
	texture,
	type,
}: {
	loading: boolean;
	texture: MinecraftTextureMetadata | null;
	type: MinecraftTextureType;
}) {
	const { t } = useTranslation();
	const typeLabel = t(`wardrobe.type.${type}`);
	const isDefault = texture?.source === "default";
	const description = texture
		? isDefault
			? t("profiles.textureSlotDefault", { type: typeLabel })
			: t("profiles.textureSlotReady", { type: typeLabel })
		: t("profiles.textureSlotEmpty", { type: typeLabel });

	return (
		<div className="rounded-xl bg-secondary/45 p-3">
			<div className="flex items-center gap-2 text-xs font-semibold text-foreground">
				<Icon
					name={type === "skin" ? "TShirt" : "Flag"}
					className="size-4 text-primary"
				/>
				<span>{typeLabel}</span>
			</div>
			{loading ? (
				<div className="mt-2 space-y-1.5" role="status">
					<span className="sr-only">
						{t("profiles.textureMetadataLoading")}
					</span>
					<Skeleton className="h-3 w-24" />
					<Skeleton className="h-3 w-16" />
				</div>
			) : (
				<>
					<p className="mt-1.5 text-xs leading-5 text-muted-foreground">
						{description}
					</p>
					{texture ? (
						<p className="mt-0.5 truncate font-mono text-[11px] text-muted-foreground/85">
							{texture.texture_model} · {texture.width}×{texture.height}
						</p>
					) : null}
				</>
			)}
		</div>
	);
}
