import { logger } from "@/lib/logger";
import { adminMinecraftProfileService } from "@/services/adminService";
import type { MinecraftTextureMetadata } from "@/types/api";

export function findBoundSkinTexture(textures: MinecraftTextureMetadata[]) {
	return textures.find(
		(texture) => texture.texture_type === "skin" && texture.source === "bound",
	);
}

export async function loadMinecraftProfileSkinUrl(profileUuid: string) {
	try {
		const textures =
			await adminMinecraftProfileService.listTextures(profileUuid);
		return findBoundSkinTexture(textures)?.url ?? null;
	} catch (error) {
		logger.warn("Failed to load Minecraft profile skin avatar", error);
		return null;
	}
}
