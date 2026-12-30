import { usePollingTexturePreview } from "@/hooks/usePollingTexturePreview";
import { cn } from "@/lib/utils";
import type { MinecraftTextureType } from "@/types/api";
import { MinecraftCapeFace } from "./MinecraftCapeFace";

type MinecraftTextureImagePreviewAspect = "wide" | "portrait";

type MinecraftTextureImagePreviewProps = {
	alt: string;
	aspect?: MinecraftTextureImagePreviewAspect;
	className?: string;
	draggable?: boolean;
	previewUrl?: string | null;
	textureType?: MinecraftTextureType;
	textureUrl: string;
};

const CHECKERBOARD_BACKGROUND =
	"bg-[linear-gradient(45deg,hsl(var(--muted))_25%,transparent_25%),linear-gradient(-45deg,hsl(var(--muted))_25%,transparent_25%),linear-gradient(45deg,transparent_75%,hsl(var(--muted))_75%),linear-gradient(-45deg,transparent_75%,hsl(var(--muted))_75%)] bg-[length:18px_18px] bg-[position:0_0,0_9px,9px_-9px,-9px_0]";

const PREVIEW_ASPECT_CLASS: Record<MinecraftTextureImagePreviewAspect, string> =
	{
		portrait: "aspect-[4/5]",
		wide: "aspect-square",
	};

export function MinecraftTextureImagePreview({
	alt,
	aspect = "wide",
	className,
	draggable,
	previewUrl,
	textureType = "skin",
	textureUrl,
}: MinecraftTextureImagePreviewProps) {
	// Capes never get a generated preview; show the cropped front face of the
	// raw sheet instead of polling a preview that will not exist.
	const { src } = usePollingTexturePreview(
		textureType === "cape" ? null : previewUrl,
		textureUrl,
	);

	return (
		<div
			className={cn(
				"flex items-center justify-center overflow-hidden p-4",
				CHECKERBOARD_BACKGROUND,
				PREVIEW_ASPECT_CLASS[aspect],
				className,
			)}
		>
			{textureType === "cape" ? (
				<MinecraftCapeFace
					src={src}
					alt={alt}
					draggable={draggable}
					className="h-full max-h-full max-w-full"
				/>
			) : (
				<img
					src={src}
					alt={alt}
					crossOrigin="anonymous"
					draggable={draggable}
					className="size-full object-contain [image-rendering:pixelated]"
				/>
			)}
		</div>
	);
}
