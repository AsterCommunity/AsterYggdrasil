import { useEffect, useState } from "react";
import { MinecraftSkinAvatar } from "@/components/yggdrasil/MinecraftSkinAvatar";
import { loadMinecraftProfileSkinUrl } from "@/lib/minecraftSkins";

type MinecraftProfileAvatarProps = {
	className?: string;
	imageTestId?: string;
	name: string;
	profileUuid: string;
	testId?: string;
};

/**
 * Skin avatar for a Minecraft profile: resolves the bound skin texture for the
 * profile and hands the URL to MinecraftSkinAvatar. Used wherever a profile
 * only carries its name/UUID (admin identity lists, user detail, etc.).
 */
export function MinecraftProfileAvatar({
	className,
	imageTestId,
	name,
	profileUuid,
	testId,
}: MinecraftProfileAvatarProps) {
	const [skinUrl, setSkinUrl] = useState<string | null>(null);

	useEffect(() => {
		const controller = new AbortController();
		setSkinUrl(null);
		if (!profileUuid) return;
		void loadMinecraftProfileSkinUrl(profileUuid, controller.signal).then(
			(url) => {
				if (!controller.signal.aborted) setSkinUrl(url);
			},
		);
		return () => controller.abort();
	}, [profileUuid]);

	return (
		<MinecraftSkinAvatar
			className={className}
			imageTestId={imageTestId}
			name={name}
			skinUrl={skinUrl}
			testId={testId}
		/>
	);
}
