import { logger } from "@/lib/logger";
import { adminMinecraftProfileService } from "@/services/adminService";
import { isRequestCanceled } from "@/services/http";
import type { MinecraftTextureMetadata } from "@/types/api";

export function findBoundSkinTexture(textures: MinecraftTextureMetadata[]) {
	return textures.find(
		(texture) => texture.texture_type === "skin" && texture.source === "bound",
	);
}

export async function loadMinecraftProfileSkinUrl(
	profileUuid: string,
	signal?: AbortSignal,
) {
	try {
		const textures = await adminMinecraftProfileService.listTextures(
			profileUuid,
			signal,
		);
		return findBoundSkinTexture(textures)?.url ?? null;
	} catch (error) {
		if (!isRequestCanceled(error)) {
			logger.warn("Failed to load Minecraft profile skin avatar", error);
		}
		return null;
	}
}
