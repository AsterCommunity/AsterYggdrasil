import type { SyntheticEvent } from "react";
import { cn } from "@/lib/utils";

type MinecraftCapeFaceProps = {
	alt: string;
	className?: string;
	draggable?: boolean;
	imageTestId?: string;
	onError?: (event: SyntheticEvent<HTMLImageElement>) => void;
	src: string;
};

/**
 * Crops the cape's outer (visibly worn) face from a 64×32-layout cape sheet.
 * Valid cape uploads are normalized to that layout (including HD and padded
 * legacy 22×17 canvases), so the normalized crop (1,1)–(11,17) works for all of
 * them: the image is scaled to 640% × 200% of the 10×16 box and shifted so only
 * the front face stays visible.
 */
export function MinecraftCapeFace({
	alt,
	className,
	draggable,
	imageTestId,
	onError,
	src,
}: MinecraftCapeFaceProps) {
	return (
		<span
			data-slot="minecraft-cape-face"
			className={cn("relative block aspect-[10/16] overflow-hidden", className)}
		>
			<img
				src={src}
				alt={alt}
				crossOrigin="anonymous"
				draggable={draggable}
				className="absolute top-0 left-0 h-[200%] w-[640%] max-w-none object-fill [image-rendering:pixelated]"
				style={{ transform: "translate(-1.5625%, -3.125%)" }}
				data-testid={imageTestId}
				onError={onError}
			/>
		</span>
	);
}
