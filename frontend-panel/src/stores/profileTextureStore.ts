import { ResourceCache } from "@/lib/resourceCache";
import type { MinecraftTextureMetadata } from "@/types/api";

export const PROFILE_TEXTURE_CACHE_TTL_MS = 10_000;
const PROFILE_TEXTURE_CACHE_MAX_ENTRIES = 100;

const profileTextureCache = new ResourceCache<MinecraftTextureMetadata[]>({
	maxEntries: PROFILE_TEXTURE_CACHE_MAX_ENTRIES,
	ttlMs: PROFILE_TEXTURE_CACHE_TTL_MS,
});

/**
 * Cache owner for per-profile texture lookups. The profiles page resolves
 * the same UUID twice per render (detail panel + list avatar strip) and the
 * avatar strip repeats every UUID across page switches, so raw service calls
 * fan out into duplicate identical requests. The yggdrasil service stays a
 * pure adapter; this module is the single explicit home for profile texture
 * caching: in-flight deduplication, a short TTL, consumer cancellation,
 * explicit invalidation plus force refresh after bind/unbind/upload mutations.
 */
export const profileTextureStore = {
	getProfileTextures(
		uuid: string,
		loader: (signal: AbortSignal) => Promise<MinecraftTextureMetadata[]>,
		options: { force?: boolean; signal?: AbortSignal } = {},
	) {
		return profileTextureCache.load(uuid, loader, options);
	},

	/**
	 * Resolves the bound skin avatar URL for a profile through the shared
	 * texture cache; null when the profile has no bound skin.
	 */
	async getProfileSkinTextureUrl(
		uuid: string,
		loader: (signal: AbortSignal) => Promise<MinecraftTextureMetadata[]>,
		options: { force?: boolean; signal?: AbortSignal } = {},
	) {
		const textures = await this.getProfileTextures(uuid, loader, options);
		const skin =
			textures.find(
				(texture) =>
					texture.texture_type === "skin" && texture.source === "bound",
			) ??
			textures.find(
				(texture) =>
					texture.texture_type === "skin" && texture.source === "default",
			);
		return skin?.url ?? null;
	},

	/** Drops one profile's cached textures (e.g. after a wardrobe-side bind). */
	invalidateProfileTextures(uuid: string) {
		profileTextureCache.invalidate(uuid);
	},

	/** Test hook: drops the whole cache between test files. */
	clearProfileTextures() {
		profileTextureCache.clear();
	},
};
