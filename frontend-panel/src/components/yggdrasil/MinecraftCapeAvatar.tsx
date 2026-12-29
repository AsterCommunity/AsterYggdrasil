import { useState } from "react";
import { Icon } from "@/components/ui/icon";
import { resolveRootUrl } from "@/config/app";
import { cn } from "@/lib/utils";

type MinecraftCapeAvatarProps = {
	className?: string;
	imageTestId?: string;
	name: string;
	capeUrl: string | null;
	testId?: string;
};

/**
 * Cape avatar cropped from the texture's top-left 22×17 cape region, the
 * same slot convention MinecraftSkinAvatar uses for the 8×8 head. A square
 * outer slot keeps list rows aligned while the cape keeps its 22:17 shape.
 */
export function MinecraftCapeAvatar({
	className,
	imageTestId,
	name,
	capeUrl,
	testId,
}: MinecraftCapeAvatarProps) {
	const [failedUrl, setFailedUrl] = useState<string | null>(null);
	const resolvedSource = capeUrl ? resolveRootUrl(capeUrl) : null;
	const resolvedCapeUrl =
		resolvedSource && resolvedSource !== failedUrl ? resolvedSource : null;

	return (
		<span
			aria-hidden="true"
			className={cn(
				"grid size-8 shrink-0 place-items-center overflow-hidden text-muted-foreground",
				className,
			)}
			data-testid={testId}
			title={name}
		>
			{resolvedCapeUrl ? (
				<span className="relative block aspect-[22/17] max-h-full w-full overflow-hidden">
					<img
						src={resolvedCapeUrl}
						alt=""
						crossOrigin="anonymous"
						draggable={false}
						className="absolute inset-0 size-full object-cover object-left-top [image-rendering:pixelated]"
						data-testid={imageTestId}
						onError={() => setFailedUrl(resolvedCapeUrl)}
					/>
				</span>
			) : (
				<span
					data-slot="minecraft-cape-avatar-fallback"
					className="grid size-full place-items-center"
				>
					<Icon name="Flag" className="size-1/2" />
				</span>
			)}
		</span>
	);
}
