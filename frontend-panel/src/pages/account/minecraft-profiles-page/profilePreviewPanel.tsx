import { useTranslation } from "react-i18next";
import type { MinecraftProfilesPageController } from "@/components/account/profiles-page/useMinecraftProfilesPageController";
import { Button } from "@/components/ui/button";
import { Icon } from "@/components/ui/icon";
import { Skeleton } from "@/components/ui/skeleton";
import { MinecraftPreviewPanel } from "@/components/yggdrasil/MinecraftPreviewPanel";
import { useClipboard } from "@/hooks/useClipboard";

export function ProfilePreviewPanel({
	controller,
}: {
	controller: MinecraftProfilesPageController;
}) {
	const { t } = useTranslation();
	const { copied, copy } = useClipboard();
	const {
		capeTexture,
		deletingProfile,
		dispatch,
		onOpenRenameDialog,
		profilesLoading,
		selectedProfile,
		skinTexture,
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
					model={skinTexture?.texture_model ?? "default"}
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
							<h2 className="truncate text-2xl font-semibold tracking-normal text-foreground">
								{selectedProfile.name}
							</h2>
							<p className="mt-0.5 text-xs text-muted-foreground">
								{t("account.overview.identityType")}
							</p>
						</div>
						<div className="flex flex-wrap gap-2">
							{(["skin", "cape"] as const).map((slot) => (
								<Button
									key={slot}
									type="button"
									variant="outline"
									size="sm"
									className="rounded-lg"
									onClick={() => {
										dispatch({ type: "textureType", value: slot });
										dispatch({ type: "textureManageDialogOpen", value: true });
									}}
								>
									<Icon
										name={slot === "skin" ? "TShirt" : "Flag"}
										className="size-4"
									/>
									{t(
										slot === "skin"
											? "profiles.manageSkinAction"
											: "profiles.manageCapeAction",
									)}
								</Button>
							))}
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
							<Button
								type="button"
								variant="outline"
								size="sm"
								className="rounded-lg"
								aria-label={t("profiles.copyUuid")}
								onClick={() => void copy(selectedProfile.id)}
							>
								<Icon name={copied ? "Check" : "Copy"} className="size-4" />
								{t("profiles.copyUuid")}
							</Button>
						</div>
					</div>

					<div className="rounded-xl bg-destructive/8 p-3.5">
						<div className="text-sm font-semibold text-destructive">
							{t("profiles.dangerZoneTitle")}
						</div>
						<p className="mt-1 text-xs leading-5 text-destructive">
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
