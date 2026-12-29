import { useTranslation } from "react-i18next";
import type { PublicTextureLibraryTextureMetadata } from "@/types/api";
import { MinecraftCapeAvatar } from "./MinecraftCapeAvatar";
import { MinecraftSkinAvatar } from "./MinecraftSkinAvatar";

type TextureLibraryTextureAvatarTexture = Pick<
	PublicTextureLibraryTextureMetadata,
	"id" | "name" | "texture_type" | "url"
>;

type TextureLibraryTextureAvatarProps = {
	className?: string;
	imageTestId?: string;
	texture: TextureLibraryTextureAvatarTexture;
	testId?: string;
};

export function TextureLibraryTextureAvatar({
	className,
	imageTestId,
	testId,
	texture,
}: TextureLibraryTextureAvatarProps) {
	const { t } = useTranslation();
	const label =
		texture.name ||
		t("wardrobe.texturePreviewAlt", {
			type: t(`wardrobe.type.${texture.texture_type}`),
		});

	if (texture.texture_type === "skin") {
		return (
			<MinecraftSkinAvatar
				name={label}
				skinUrl={texture.url}
				className={className}
				testId={testId}
				imageTestId={imageTestId}
			/>
		);
	}

	return (
		<MinecraftCapeAvatar
			name={label}
			capeUrl={texture.url}
			className={className}
			testId={testId}
			imageTestId={imageTestId}
		/>
	);
}
