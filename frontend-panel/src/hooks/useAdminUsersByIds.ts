import { useResourceQuery } from "@/hooks/useResourceQuery";
import { adminLookupResource } from "@/services/adminLookupResource";
import { isRequestCanceled } from "@/services/http";
import type { AdminUserInfo } from "@/types/api";

/**
 * Hydrates admin user summaries for the ids a list page needs to render
 * (Minecraft identity owners, audit actors). Failed lookups resolve to `null`
 * so the caller can fall back to an id label; successful lookups share the
 * admin lookup cache (TTL, capacity, in-flight dedupe and consumer abort).
 */
export function useAdminUsersByIds(ids: readonly number[]) {
	const requestedKey = [...new Set(ids)]
		.filter((id) => id > 0)
		.sort((left, right) => left - right)
		.join(",");
	const { data } = useResourceQuery<Record<number, AdminUserInfo | null>>({
		deps: [requestedKey],
		enabled: requestedKey.length > 0,
		load: async ({ signal }) => {
			const requestedIds = requestedKey.split(",").map(Number);
			const entries = await Promise.all(
				requestedIds.map(async (id) => {
					try {
						return [
							id,
							await adminLookupResource.getUser(id, { signal }),
						] as const;
					} catch (error) {
						if (isRequestCanceled(error)) throw error;
						return [id, null] as const;
					}
				}),
			);
			return Object.fromEntries(entries);
		},
	});
	return data ?? {};
}
