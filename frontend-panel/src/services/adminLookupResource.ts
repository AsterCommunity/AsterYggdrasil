import { ResourceCache } from "@/lib/resourceCache";
import type { AdminUserInfo } from "@/types/api";
import { adminUserService } from "./adminService";

export const ADMIN_LOOKUP_CACHE_TTL_MS = 30_000;
const ADMIN_LOOKUP_CACHE_MAX_ENTRIES = 100;

const adminUserLookupCache = new ResourceCache<AdminUserInfo>({
	maxEntries: ADMIN_LOOKUP_CACHE_MAX_ENTRIES,
	ttlMs: ADMIN_LOOKUP_CACHE_TTL_MS,
});

/**
 * Shared admin lookup cache. Owned by the authenticated admin area, never
 * persisted across sessions; entries carry their own TTL, bounded capacity,
 * shared in-flight requests and consumer abort.
 */
export const adminLookupResource = {
	getUser(id: number, options: { force?: boolean; signal?: AbortSignal } = {}) {
		return adminUserLookupCache.load(
			`user:${id}`,
			(signal) => adminUserService.get(id, signal),
			options,
		);
	},
	invalidateUser(id: number) {
		adminUserLookupCache.invalidate(`user:${id}`);
	},
	invalidateAll() {
		adminUserLookupCache.clear();
	},
};
