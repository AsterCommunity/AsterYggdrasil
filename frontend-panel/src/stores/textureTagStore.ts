import { ResourceCache } from "@/lib/resourceCache";
import type {
	MinecraftTextureTagPage,
	MinecraftTextureTagQuery,
	PublicTextureLibraryTagPage,
	PublicTextureLibraryTagQuery,
} from "@/types/api";

export const TEXTURE_TAG_CACHE_TTL_MS = 60_000;
const TEXTURE_TAG_CACHE_MAX_ENTRIES = 100;

const textureTagCaches = {
	textureTagPageCache: new ResourceCache<MinecraftTextureTagPage>({
		maxEntries: TEXTURE_TAG_CACHE_MAX_ENTRIES,
		ttlMs: TEXTURE_TAG_CACHE_TTL_MS,
	}),
	publicTextureTagPageCache: new ResourceCache<PublicTextureLibraryTagPage>({
		maxEntries: TEXTURE_TAG_CACHE_MAX_ENTRIES,
		ttlMs: TEXTURE_TAG_CACHE_TTL_MS,
	}),
};

function tagPageCacheKey(params: {
	after_id?: number | null;
	after_name?: string | null;
	after_sort_order?: number | null;
	keyword?: string | null;
	limit?: number | null;
}) {
	return JSON.stringify({
		after_id: params.after_id ?? null,
		after_name: params.after_name ?? null,
		after_sort_order: params.after_sort_order ?? null,
		keyword: params.keyword?.trim() || "",
		limit: params.limit ?? null,
	});
}

/**
 * Cache owner for texture-tag lookups shared across pickers (wardrobe and
 * public library tag filters). The yggdrasil service stays a pure adapter;
 * this module is the single explicit home for tag caching: normalized query
 * key, 60s TTL, bounded capacity, in-flight deduplication, consumer
 * cancellation and explicit force refresh.
 */
export const textureTagStore = {
	getTextureTagPage(
		params: MinecraftTextureTagQuery,
		loader: (signal: AbortSignal) => Promise<MinecraftTextureTagPage>,
		options: { force?: boolean; signal?: AbortSignal } = {},
	) {
		return textureTagCaches.textureTagPageCache.load(
			tagPageCacheKey(params),
			loader,
			options,
		);
	},
	getPublicTextureTagPage(
		params: PublicTextureLibraryTagQuery,
		loader: (signal: AbortSignal) => Promise<PublicTextureLibraryTagPage>,
		options: { force?: boolean; signal?: AbortSignal } = {},
	) {
		return textureTagCaches.publicTextureTagPageCache.load(
			tagPageCacheKey(params),
			loader,
			options,
		);
	},
	clearTextureTagPages() {
		textureTagCaches.textureTagPageCache.clear();
	},
	clearPublicTextureTagPages() {
		textureTagCaches.publicTextureTagPageCache.clear();
	},
};
