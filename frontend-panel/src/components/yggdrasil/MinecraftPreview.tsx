import { useState } from "react";
import { resolveRootUrl } from "@/config/app";
import { cn } from "@/lib/utils";

export type MinecraftPreviewProps = {
	capeUrl?: string | null;
	className?: string;
	emptyDescription?: string;
	emptyTitle?: string;
	failedDescription?: string;
	failedTitle?: string;
	frameClassName?: string;
	label: string;
	noSkinLabel?: string;
	playerName?: string | null;
	showHeader?: boolean;
	skinUrl?: string | null;
};

/**
 * Temporary flat preview: the skinview3d dependency was removed until the
 * in-house renderer lands, so the stage shows the texture image directly on
 * a neutral background. The component API is the one the renderer will use.
 */
export function MinecraftPreview({
	capeUrl,
	className,
	emptyDescription = "PNG skins render here with rotation and idle animation.",
	emptyTitle = "Upload a skin to preview",
	failedDescription = "The texture URL could not be loaded by the viewer.",
	failedTitle = "Preview failed",
	frameClassName,
	label,
	noSkinLabel = "No skin texture",
	playerName,
	showHeader = true,
	skinUrl,
}: MinecraftPreviewProps) {
	const resolvedSkinUrl = skinUrl ? resolveRootUrl(skinUrl) : null;
	const resolvedCapeUrl = capeUrl ? resolveRootUrl(capeUrl) : null;
	const previewUrl = resolvedSkinUrl || resolvedCapeUrl || null;
	const [failedUrl, setFailedUrl] = useState<string | null>(null);
	const failed = previewUrl !== null && failedUrl === previewUrl;
	const hasPreview = previewUrl !== null && !failed;

	return (
		<div className={cn("w-full overflow-hidden rounded-xl bg-card", className)}>
			{showHeader ? (
				<div className="flex min-h-12 flex-col gap-1 border-b border-border/60 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
					<div className="min-w-0">
						<div className="truncate text-sm font-semibold">{label}</div>
						<div className="truncate text-xs text-muted-foreground">
							{playerName || noSkinLabel}
						</div>
					</div>
				</div>
			) : null}
			<div className={cn("relative h-[26rem]", frameClassName)}>
				{/* 中性舞台：不让主题色影响 Minecraft Skin 的真实颜色 */}
				<div
					data-theme-surface="preview-stage"
					aria-hidden="true"
					className="absolute inset-0 bg-secondary"
				/>
				{hasPreview ? (
					<div className="relative grid size-full place-items-center p-6">
						<img
							src={previewUrl}
							alt={playerName || label}
							crossOrigin="anonymous"
							draggable={false}
							className="max-h-full max-w-full object-contain [image-rendering:pixelated]"
							onError={() => setFailedUrl(previewUrl)}
						/>
					</div>
				) : (
					<div className="absolute inset-0 grid place-items-center p-6 text-center">
						<div className="rounded-xl bg-card/90 px-4 py-3 shadow-sm">
							<div className="text-sm font-semibold">
								{failed ? failedTitle : emptyTitle}
							</div>
							<p className="mt-1 max-w-52 text-xs leading-5 text-muted-foreground">
								{failed ? failedDescription : emptyDescription}
							</p>
						</div>
					</div>
				)}
			</div>
		</div>
	);
}
