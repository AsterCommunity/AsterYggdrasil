import { useEffect, useRef, useState } from "react";
import { adminUserService } from "@/services/adminService";
import type { AdminUserInfo } from "@/types/api";

/**
 * Hydrates admin user summaries for the ids a list page needs to render
 * (Minecraft identity owners, audit actors). Failed lookups cache `null` so
 * the caller can fall back to an id label without retrying on every render.
 */
export function useAdminUsersByIds(ids: readonly number[]) {
	const requestedKey = [...new Set(ids)]
		.filter((id) => id > 0)
		.sort((left, right) => left - right)
		.join(",");
	const [usersById, setUsersById] = useState<
		Record<number, AdminUserInfo | null>
	>({});
	const pendingRef = useRef(new Set<number>());

	useEffect(() => {
		if (!requestedKey) return;
		const missing = requestedKey
			.split(",")
			.map(Number)
			.filter((id) => !(id in usersById) && !pendingRef.current.has(id));
		if (missing.length === 0) return;
		for (const id of missing) pendingRef.current.add(id);
		void Promise.all(
			missing.map(async (id) => {
				try {
					return [id, await adminUserService.get(id)] as const;
				} catch {
					return [id, null] as const;
				}
			}),
		).then((entries) => {
			for (const [id] of entries) pendingRef.current.delete(id);
			setUsersById((current) => ({
				...current,
				...Object.fromEntries(entries),
			}));
		});
	}, [requestedKey, usersById]);

	return usersById;
}
