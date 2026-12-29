import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import {
	ContextMenu,
	ContextMenuContent,
	ContextMenuItem,
	ContextMenuSeparator,
	ContextMenuTrigger,
} from "@/components/ui/context-menu";
import { Icon } from "@/components/ui/icon";
import { MinecraftTextureImagePreview } from "@/components/yggdrasil/MinecraftTextureImagePreview";
import { TextureTagChips } from "@/components/yggdrasil/TextureTagList";
import { formatBytes } from "@/lib/numberUnit";
import { cn } from "@/lib/utils";
import type { MinecraftWardrobeTextureMetadata } from "@/types/api";
import { LibraryStatusBadge, textureLabel } from "./WardrobeTextureSummary";

export function WardrobeTextureCard({
	active,
	date,
	onBind,
	onDelete,
	onEdit,
	onSelect,
	texture,
}: {
	active: boolean;
	date: ReactNode;
	onBind: () => void;
	onDelete: () => void;
	onEdit: () => void;
	onSelect: () => void;
	texture: MinecraftWardrobeTextureMetadata;
}) {
	const { t } = useTranslation();
	const label = textureLabel(texture);

	return (
		<ContextMenu>
			<ContextMenuTrigger className="min-w-0">
				<button
					type="button"
					data-testid={`wardrobe-texture-card-${texture.id}`}
					className={cn(
						"group grid w-full overflow-hidden rounded-md border bg-background text-left shadow-xs transition hover:-translate-y-0.5 hover:border-primary/45 hover:shadow-md focus-visible:outline-none focus-visible:ring-3 focus-visible:ring-ring/35",
						active
							? "border-primary/70 ring-2 ring-primary/20"
							: "border-border/70",
					)}
					onClick={onSelect}
				>
					<WardrobeTexturePreview texture={texture} compact />
					<div className="grid gap-1.5 border-t border-border/70 bg-muted/30 p-2.5">
						<div className="flex min-w-0 items-center justify-between gap-2">
							<div className="truncate text-xs font-semibold">{label}</div>
							<div className="flex shrink-0 items-center gap-1">
								<span className="rounded-md bg-background/80 px-1.5 py-0.5 text-[0.6875rem] text-muted-foreground">
									{t(`wardrobe.type.${texture.texture_type}`)}
								</span>
								{texture.library_status !== "private" ? (
									<LibraryStatusBadge status={texture.library_status} compact />
								) : null}
							</div>
						</div>
						<div className="flex items-center justify-between gap-2 text-[0.6875rem] text-muted-foreground">
							<span>{formatBytes(texture.file_size)}</span>
							<span className="text-right">{date}</span>
						</div>
						<TextureTagChips tags={texture.tags} />
					</div>
				</button>
			</ContextMenuTrigger>
			<ContextMenuContent className="w-44 border-border/70 bg-popover/95 p-1.5 text-popover-foreground shadow-xl shadow-black/10 backdrop-blur-xl">
				<ContextMenuItem
					render={
						<button
							type="button"
							data-testid={`wardrobe-context-bind-${texture.id}`}
						/>
					}
					className="flex min-h-9 w-full items-center gap-2 rounded-md px-2.5 py-2 text-left text-sm transition-colors hover:bg-accent focus:bg-accent"
					onClick={onBind}
				>
					<Icon name="User" className="size-4 text-muted-foreground" />
					<span>{t("wardrobe.bindToProfile")}</span>
				</ContextMenuItem>
				<ContextMenuItem
					render={
						<button
							type="button"
							data-testid={`wardrobe-context-edit-${texture.id}`}
						/>
					}
					className="flex min-h-9 w-full items-center gap-2 rounded-md px-2.5 py-2 text-left text-sm transition-colors hover:bg-accent focus:bg-accent"
					onClick={onEdit}
				>
					<Icon name="PencilSimple" className="size-4 text-muted-foreground" />
					<span>{t("wardrobe.editAction")}</span>
				</ContextMenuItem>
				<ContextMenuSeparator className="my-1 h-px bg-border/60" />
				<ContextMenuItem
					render={
						<button
							type="button"
							data-testid={`wardrobe-context-delete-${texture.id}`}
						/>
					}
					variant="destructive"
					className="flex min-h-9 w-full items-center gap-2 rounded-md px-2.5 py-2 text-left text-sm text-destructive transition-colors hover:bg-destructive/10 focus:bg-destructive/10"
					onClick={onDelete}
				>
					<Icon name="Trash" className="size-4" />
					<span>{t("wardrobe.deleteAction")}</span>
				</ContextMenuItem>
			</ContextMenuContent>
		</ContextMenu>
	);
}

export function WardrobeTexturePreview({
	compact,
	texture,
}: {
	compact?: boolean;
	texture: MinecraftWardrobeTextureMetadata;
}) {
	const { t } = useTranslation();
	const alt = t("wardrobe.texturePreviewAlt", {
		type: t(`wardrobe.type.${texture.texture_type}`),
	});

	return (
		<MinecraftTextureImagePreview
			alt={alt}
			aspect={compact ? "wide" : "portrait"}
			previewUrl={texture.preview_url}
			textureUrl={texture.url}
		/>
	);
}
