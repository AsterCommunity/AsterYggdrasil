import { type FormEvent, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Field } from "@/components/common/FormControls";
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
import { getApiErrorMessage } from "@/hooks/useApiError";
import { cn } from "@/lib/utils";
import { ApiError } from "@/services/http";
import { yggdrasilService } from "@/services/yggdrasilService";
import { useAuthStore } from "@/stores/authStore";
import type { PublicTextureLibraryTextureMetadata } from "@/types/api";

export function PublicTextureCopyDialog({
	onCopied,
	onOpenChange,
	open,
	texture,
}: {
	onCopied?: () => void;
	onOpenChange: (open: boolean) => void;
	open: boolean;
	texture: PublicTextureLibraryTextureMetadata | null;
}) {
	const { t } = useTranslation();
	const textureQuota = useAuthStore((state) => state.user?.quotas ?? null);
	const refreshQuotas = useAuthStore((state) => state.refreshQuotas);
	const textureQuotaReached = textureQuota?.remaining_textures === 0;
	const [copying, setCopying] = useState(false);
	const [copyName, setCopyName] = useState("");
	const [copyError, setCopyError] = useState<string | null>(null);

	useEffect(() => {
		if (open && texture) {
			setCopyName(texture.name);
			setCopyError(null);
		}
	}, [open, texture]);

	function clearCopyDialogStateAfterClose() {
		if (open) return;
		setCopyName("");
		setCopyError(null);
	}

	async function copyTexture(event: FormEvent<HTMLFormElement>) {
		event.preventDefault();
		if (!texture) return;
		if (textureQuotaReached) {
			toast.error(t("wardrobe.quotaReachedToast"));
			return;
		}
		setCopying(true);
		setCopyError(null);
		try {
			const copied = await yggdrasilService.copyPublicTextureToWardrobe(
				texture.id,
				{
					display_name: copyName.trim() || null,
				},
			);
			toast.success(t("library.copySuccess", { name: copied.name }));
			void refreshQuotas().catch(() => undefined);
			onOpenChange(false);
			onCopied?.();
		} catch (error) {
			if (
				error instanceof ApiError &&
				error.code === "wardrobe.texture_name_taken"
			) {
				setCopyError(t("library.copyNameTaken"));
			} else {
				toast.error(getApiErrorMessage(error));
			}
		} finally {
			setCopying(false);
		}
	}

	return (
		<Dialog open={open} onOpenChange={onOpenChange}>
			<DialogContent
				keepMounted
				className="grid-rows-[auto_minmax(0,1fr)_auto] sm:max-w-md"
				onAnimationEnd={clearCopyDialogStateAfterClose}
			>
				<DialogHeader>
					<DialogTitle>{t("library.copyDialogTitle")}</DialogTitle>
					<DialogDescription>
						{texture
							? t("library.copyDialogDescription", {
									name: texture.name,
								})
							: t("library.detailFallback")}
					</DialogDescription>
				</DialogHeader>

				{texture ? (
					<form
						id="public-texture-copy-form"
						className="focus-ring-space min-h-0 space-y-3 overflow-y-auto"
						onSubmit={(event) => void copyTexture(event)}
					>
						{textureQuota && textureQuota.max_textures > 0 ? (
							<p
								role="status"
								className={cn(
									"text-xs",
									textureQuotaReached
										? "font-medium text-destructive"
										: "text-muted-foreground",
								)}
							>
								{textureQuotaReached
									? t("wardrobe.quotaReached", {
											used: textureQuota.used_textures,
											max: textureQuota.max_textures,
										})
									: t("wardrobe.quotaRemaining", {
											used: textureQuota.used_textures,
											max: textureQuota.max_textures,
											remaining: textureQuota.remaining_textures ?? 0,
										})}
							</p>
						) : null}
						<Field
							label={t("library.copyNameLabel")}
							htmlFor="public-texture-copy-name"
							description={t("library.copyNameHelp")}
							descriptionId="public-texture-copy-name-help"
							error={copyError ?? undefined}
							errorId="public-texture-copy-name-error"
						>
							<Input
								id="public-texture-copy-name"
								value={copyName}
								maxLength={96}
								disabled={copying}
								aria-invalid={copyError ? true : undefined}
								aria-describedby={
									copyError
										? "public-texture-copy-name-error"
										: "public-texture-copy-name-help"
								}
								onChange={(event) => {
									setCopyName(event.currentTarget.value);
									setCopyError(null);
								}}
							/>
						</Field>
					</form>
				) : null}

				<DialogFooter>
					<Button
						type="button"
						variant="outline"
						disabled={copying}
						onClick={() => onOpenChange(false)}
					>
						{t("common.cancel")}
					</Button>
					<Button
						type="submit"
						form="public-texture-copy-form"
						disabled={!texture || copying || textureQuotaReached}
					>
						<Icon
							name={copying ? "Spinner" : "Copy"}
							className={cn("size-4", copying && "animate-spin")}
						/>
						{copying ? t("library.copying") : t("library.copyConfirmAction")}
					</Button>
				</DialogFooter>
			</DialogContent>
		</Dialog>
	);
}
