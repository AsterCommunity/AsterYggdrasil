import { useState } from "react";
import { Icon } from "@/components/ui/icon";
import { resolveRootUrl } from "@/config/app";
import { cn } from "@/lib/utils";
import { MinecraftCapeFace } from "./MinecraftCapeFace";

type MinecraftCapeAvatarProps = {
	className?: string;
	imageTestId?: string;
	name: string;
	capeUrl: string | null;
	testId?: string;
};

/**
 * Cape avatar cropped to only the cape's front face (10×16), the same idea as
 * MinecraftSkinAvatar cropping the 8×8 head out of the skin sheet. A square
 * outer slot keeps list rows aligned while the cape keeps its 10:16 shape.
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
				<MinecraftCapeFace
					src={resolvedCapeUrl}
					alt=""
					className="h-full max-h-full max-w-full"
					draggable={false}
					imageTestId={imageTestId}
					onError={() => setFailedUrl(resolvedCapeUrl)}
				/>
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
