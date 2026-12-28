import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import type { MinecraftProfilesPageController } from "@/components/account/profiles-page/useMinecraftProfilesPageController";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
	Dialog,
	DialogContent,
	DialogDescription,
	DialogFooter,
	DialogHeader,
	DialogTitle,
} from "@/components/ui/dialog";
import { Icon } from "@/components/ui/icon";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Skeleton } from "@/components/ui/skeleton";
import { MinecraftTextureImagePreview } from "@/components/yggdrasil/MinecraftTextureImagePreview";
import { TextureUploadForm } from "@/components/yggdrasil/TextureUploadForm";
import { cn } from "@/lib/utils";
import { accountPaths } from "@/router/routePaths";
import type { MinecraftTextureMetadata } from "@/types/api";

const WARDROBE_SKELETON_KEYS = [
	"wardrobe-skeleton-1",
	"wardrobe-skeleton-2",
	"wardrobe-skeleton-3",
	"wardrobe-skeleton-4",
] as const;

export function ProfileTextureDialogs({
	controller,
}: {
	controller: MinecraftProfilesPageController;
}) {
	const { t } = useTranslation();
	const {
		activeTexture,
		bindingTextureId,
		dispatch,
		loading,
		model,
		onBindWardrobeTexture,
		onDeleteTexture,
		onDragTextureFile,
		onDropTextureFile,
		onLeaveTextureDropZone,
		onOpenDeleteTextureDialog,
		onOpenTextureDialog,
		onSelectTextureFile,
		onUploadTexture,
		selectedProfile,
		selectedUuid,
		state,
		texturesLoading,
		wardrobeLoading,
		wardrobeTextures,
	} = controller;

	const activeType = state.textureType;
	const activeTypeLabel = t(`wardrobe.type.${activeType}`);
	const isDefaultTexture = activeTexture?.source === "default";
	const hasBoundTexture = Boolean(activeTexture && !isDefaultTexture);
	const slotDescription = activeTexture
		? isDefaultTexture
			? t("profiles.textureSlotDefault", { type: activeTypeLabel })
			: t("profiles.textureSlotReady", { type: activeTypeLabel })
		: t("profiles.textureSlotEmpty", { type: activeTypeLabel });

	return (
		<>
			<Dialog
				open={state.textureManageDialogOpen}
				onOpenChange={(open) =>
					dispatch({ type: "textureManageDialogOpen", value: open })
				}
			>
				<DialogContent keepMounted className="sm:max-w-2xl">
					<DialogHeader>
						<DialogTitle>{t("profiles.textureTitle")}</DialogTitle>
						<DialogDescription>
							{selectedProfile
								? t("profiles.textureManageDialogDescription", {
										name: selectedProfile.name,
									})
								: t("profiles.workbenchEmptyHint")}
						</DialogDescription>
					</DialogHeader>

					<div className="grid min-h-0 gap-4">
						<div className="relative grid grid-cols-2 rounded-xl bg-secondary p-1">
							<span
								aria-hidden="true"
								data-slot="texture-slot-indicator"
								className={cn(
									"pointer-events-none absolute top-1 bottom-1 left-1 w-[calc(50%-0.25rem)] rounded-lg bg-card transition-transform duration-200 ease-out motion-reduce:transition-none dark:bg-primary-soft",
									activeType === "cape" ? "translate-x-full" : "translate-x-0",
								)}
							/>
							{(["skin", "cape"] as const).map((slot) => {
								const active = activeType === slot;
								return (
									<button
										key={slot}
										type="button"
										aria-pressed={active}
										onClick={() =>
											dispatch({ type: "textureType", value: slot })
										}
										className={cn(
											"relative z-10 flex min-h-9 items-center justify-center gap-1.5 rounded-lg px-2 text-sm transition-colors duration-150 focus-visible:ring-3 focus-visible:ring-ring/30 focus-visible:outline-none motion-reduce:transition-none",
											active
												? "font-semibold text-foreground dark:text-sidebar-accent-foreground"
												: "font-medium text-muted-foreground hover:text-foreground",
										)}
									>
										<Icon
											name={slot === "skin" ? "TShirt" : "Flag"}
											className="size-4"
										/>
										{t(`wardrobe.type.${slot}`)}
									</button>
								);
							})}
						</div>

						<div className="grid gap-3 rounded-xl bg-secondary/45 p-3">
							<div className="flex flex-wrap items-center justify-between gap-2">
								<div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-sm">
									<Icon
										name={activeType === "skin" ? "TShirt" : "Flag"}
										className="size-4 shrink-0 text-primary"
									/>
									<span className="font-semibold text-foreground">
										{activeTypeLabel}
									</span>
									<span className="text-muted-foreground">
										{slotDescription}
									</span>
								</div>
								<div className="flex flex-wrap gap-2">
									<Button
										type="button"
										size="sm"
										variant="outline"
										disabled={!selectedProfile || loading}
										onClick={() => onOpenTextureDialog(activeType)}
									>
										<Icon name="Upload" className="size-4" />
										{t("profiles.uploadToWardrobeAction")}
									</Button>
									<Button
										type="button"
										size="sm"
										variant="ghost"
										disabled={!selectedProfile || loading || !hasBoundTexture}
										onClick={() => onOpenDeleteTextureDialog(activeType)}
									>
										<Icon name="Trash" className="size-4" />
										{t("profiles.unbindTextureAction")}
									</Button>
								</div>
							</div>
							{texturesLoading ? (
								<div className="space-y-2" role="status">
									<span className="sr-only">
										{t("profiles.textureMetadataLoading")}
									</span>
									<Skeleton className="h-3 w-1/2" />
									<Skeleton className="h-3 w-2/3" />
								</div>
							) : null}
						</div>

						<div className="grid gap-2">
							<div className="flex items-center justify-between gap-2">
								<div className="text-sm font-semibold text-foreground">
									{t("profiles.chooseFromWardrobe")}
								</div>
								<Link
									to={accountPaths.wardrobe}
									onClick={() =>
										dispatch({
											type: "textureManageDialogOpen",
											value: false,
										})
									}
									className="inline-flex items-center gap-1 rounded-sm text-xs font-semibold text-primary hover:underline focus-visible:ring-3 focus-visible:ring-ring/30 focus-visible:outline-none"
								>
									{t("profiles.wardrobeManageLink")}
									<Icon name="ArrowRight" className="size-3.5" />
								</Link>
							</div>

							{wardrobeLoading ? (
								<div className="grid gap-2 sm:grid-cols-2" role="status">
									<span className="sr-only">
										{t("profiles.wardrobeLoading")}
									</span>
									{WARDROBE_SKELETON_KEYS.map((key) => (
										<Skeleton key={key} className="h-16 rounded-xl" />
									))}
								</div>
							) : wardrobeTextures.length === 0 ? (
								<div className="rounded-xl bg-secondary/40 px-4 py-6 text-center text-sm text-muted-foreground">
									{t("profiles.wardrobeEmptyForType", {
										type: activeTypeLabel,
									})}
								</div>
							) : (
								<div className="grid max-h-72 gap-2 overflow-y-auto pr-1 sm:grid-cols-2">
									{wardrobeTextures.map((texture) => {
										const bound =
											activeTexture?.source === "bound" &&
											activeTexture.texture_id === texture.id;
										const pending = bindingTextureId === texture.id;
										return (
											<button
												key={texture.id}
												type="button"
												aria-label={t("profiles.bindTextureActionFor", {
													name: texture.name,
												})}
												aria-pressed={bound}
												disabled={pending || bound || !selectedProfile}
												onClick={() =>
													onBindWardrobeTexture(activeType, texture.id)
												}
												className={cn(
													"flex items-center gap-3 rounded-xl p-2 text-left transition-colors focus-visible:ring-3 focus-visible:ring-ring/30 focus-visible:outline-none disabled:cursor-default",
													bound
														? "bg-primary-soft"
														: "bg-secondary/45 hover:bg-secondary/75 disabled:opacity-60",
												)}
											>
												<span className="size-14 shrink-0 overflow-hidden rounded-lg bg-secondary">
													<MinecraftTextureImagePreview
														alt=""
														aspect="wide"
														className="pointer-events-none p-1.5"
														previewUrl={texture.preview_url}
														textureUrl={texture.url}
													/>
												</span>
												<span className="min-w-0 flex-1 truncate text-sm font-medium text-foreground">
													{texture.name}
												</span>
												{pending ? (
													<Icon
														name="Spinner"
														className="size-4 animate-spin text-primary"
													/>
												) : bound ? (
													<Badge
														variant="outline"
														className="border-transparent bg-card text-primary"
													>
														{t("profiles.textureBoundCurrent")}
													</Badge>
												) : (
													<Icon
														name="ArrowRight"
														className="size-4 text-muted-foreground"
													/>
												)}
											</button>
										);
									})}
								</div>
							)}
						</div>
					</div>

					<DialogFooter>
						<Button
							type="button"
							variant="outline"
							onClick={() =>
								dispatch({ type: "textureManageDialogOpen", value: false })
							}
						>
							{t("common.close")}
						</Button>
					</DialogFooter>
				</DialogContent>
			</Dialog>

			<Dialog
				open={state.textureDialogOpen}
				onOpenChange={(open) =>
					dispatch({ type: "textureDialogOpen", value: open })
				}
			>
				<DialogContent keepMounted className="sm:max-w-lg">
					<TextureUploadForm
						description={
							selectedProfile
								? t("profiles.uploadDialogDescription", {
										name: selectedProfile.name,
										type: t(`wardrobe.type.${state.uploadTextureType}`),
									})
								: t("profiles.workbenchEmptyHint")
						}
						dragActive={state.dragActive}
						file={state.file}
						fileInputId="profile-texture-file"
						model={model}
						submitDisabled={loading || !selectedUuid || !state.file}
						submitLabel={t("profiles.uploadToWardrobeAction")}
						submitting={loading}
						submittingLabel={t("profiles.uploadToWardrobeAction")}
						textureType={state.uploadTextureType}
						textureTypeLocked
						title={t("profiles.uploadDialogTitle", {
							type: t(`wardrobe.type.${state.uploadTextureType}`),
						})}
						onCancel={() =>
							dispatch({ type: "textureDialogOpen", value: false })
						}
						onDragEnter={onDragTextureFile}
						onDragLeave={onLeaveTextureDropZone}
						onDrop={onDropTextureFile}
						onFileChange={onSelectTextureFile}
						onModelChange={(nextModel) =>
							dispatch({ type: "model", value: nextModel })
						}
						onSubmit={onUploadTexture}
						onTextureTypeChange={(nextType) => {
							dispatch({ type: "textureType", value: nextType });
							dispatch({ type: "file", value: null });
							dispatch({ type: "dragActive", value: false });
						}}
					/>
				</DialogContent>
			</Dialog>

			<Dialog
				open={state.deleteDialogOpen}
				onOpenChange={(open) =>
					dispatch({ type: "deleteDialogOpen", value: open })
				}
			>
				<DialogContent keepMounted className="sm:max-w-md">
					<DialogHeader>
						<DialogTitle>
							{t("profiles.deleteDialogTitle", {
								type: t(`wardrobe.type.${state.textureType}`),
							})}
						</DialogTitle>
						<DialogDescription>
							{selectedProfile
								? t("profiles.deleteDialogDescription", {
										name: selectedProfile.name,
									})
								: t("profiles.workbenchEmptyHint")}
						</DialogDescription>
					</DialogHeader>
					{activeTexture ? (
						<TextureDeleteSummary texture={activeTexture} />
					) : null}
					<DialogFooter>
						<Button
							type="button"
							variant="outline"
							disabled={loading}
							onClick={() =>
								dispatch({ type: "deleteDialogOpen", value: false })
							}
						>
							{t("common.cancel")}
						</Button>
						<Button
							type="button"
							variant="destructive"
							disabled={loading || !selectedUuid || !activeTexture}
							onClick={onDeleteTexture}
						>
							<Icon name={loading ? "Spinner" : "Trash"} className="size-4" />
							{t("profiles.unbindTextureAction")}
						</Button>
					</DialogFooter>
				</DialogContent>
			</Dialog>
		</>
	);
}

function TextureDeleteSummary({
	texture,
}: {
	texture: MinecraftTextureMetadata;
}) {
	const { t } = useTranslation();

	return (
		<div className="flex items-center gap-3 rounded-xl bg-secondary/45 p-2.5">
			<span className="size-14 shrink-0 overflow-hidden rounded-lg bg-secondary">
				<MinecraftTextureImagePreview
					alt=""
					aspect="wide"
					className="pointer-events-none p-1.5"
					previewUrl={texture.preview_url}
					textureUrl={texture.url}
				/>
			</span>
			<div className="min-w-0 flex-1">
				<div className="truncate text-sm font-medium text-foreground">
					{texture.display_name?.trim() || texture.name}
				</div>
				<div className="mt-0.5 text-xs text-muted-foreground">
					{t(`wardrobe.type.${texture.texture_type}`)}
				</div>
			</div>
		</div>
	);
}

export function ProfileRenameDialog({
	controller,
}: {
	controller: MinecraftProfilesPageController;
}) {
	const { t } = useTranslation();
	const {
		dispatch,
		onRenameProfile: onSubmit,
		renameDialogOpen: open,
		renameName,
		renaming,
	} = controller;

	return (
		<Dialog
			open={open}
			onOpenChange={(nextOpen) =>
				dispatch({ type: "renameDialogOpen", value: nextOpen })
			}
		>
			<DialogContent className="sm:max-w-md">
				<form className="grid gap-4" onSubmit={onSubmit}>
					<DialogHeader>
						<DialogTitle>{t("profiles.renameTitle")}</DialogTitle>
						<DialogDescription>
							{t("profiles.renameDescription")}
						</DialogDescription>
					</DialogHeader>
					<div className="grid gap-2">
						<Label htmlFor="profile-rename-name">
							{t("profiles.profileName")}
						</Label>
						<Input
							id="profile-rename-name"
							value={renameName}
							required
							autoComplete="off"
							onChange={(event) =>
								dispatch({
									type: "renameName",
									value: event.currentTarget.value,
								})
							}
						/>
					</div>
					<DialogFooter>
						<Button
							type="button"
							variant="outline"
							disabled={renaming}
							onClick={() =>
								dispatch({ type: "renameDialogOpen", value: false })
							}
						>
							{t("common.cancel")}
						</Button>
						<Button type="submit" disabled={renaming || !renameName.trim()}>
							{renaming ? (
								<Icon name="Spinner" className="mr-2 size-4 animate-spin" />
							) : (
								<Icon name="PencilSimple" className="mr-2 size-4" />
							)}
							{t("common.save")}
						</Button>
					</DialogFooter>
				</form>
			</DialogContent>
		</Dialog>
	);
}

export function ProfileDeleteDialog({
	controller,
}: {
	controller: MinecraftProfilesPageController;
}) {
	const { t } = useTranslation();
	const { deletingProfile, dispatch, onDeleteProfile, selectedProfile, state } =
		controller;

	return (
		<Dialog
			open={state.deleteProfileDialogOpen}
			onOpenChange={(nextOpen) =>
				dispatch({ type: "deleteProfileDialogOpen", value: nextOpen })
			}
		>
			<DialogContent className="sm:max-w-md">
				<DialogHeader>
					<DialogTitle>{t("profiles.deleteProfileTitle")}</DialogTitle>
					<DialogDescription>
						{selectedProfile
							? t("profiles.deleteProfileDescription", {
									name: selectedProfile.name,
								})
							: t("profiles.workbenchEmptyHint")}
					</DialogDescription>
				</DialogHeader>
				{selectedProfile ? (
					<div className="rounded-lg border border-border/70 bg-muted/20 px-3 py-2 text-sm text-muted-foreground">
						{t("profiles.deleteProfileImpact")}
					</div>
				) : null}
				<DialogFooter>
					<Button
						type="button"
						variant="outline"
						disabled={deletingProfile}
						onClick={() =>
							dispatch({ type: "deleteProfileDialogOpen", value: false })
						}
					>
						{t("common.cancel")}
					</Button>
					<Button
						type="button"
						variant="destructive"
						disabled={deletingProfile || !selectedProfile}
						onClick={onDeleteProfile}
					>
						<Icon
							name={deletingProfile ? "Spinner" : "Trash"}
							className="size-4"
						/>
						{t("profiles.deleteProfileAction")}
					</Button>
				</DialogFooter>
			</DialogContent>
		</Dialog>
	);
}
