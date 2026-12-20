import { withQuery } from "@/lib/query";
import { api } from "@/services/http";
import type {
	AdminPermissionInfo,
	PermissionLocalizationBundle,
} from "@/types/api";

/**
 * Reads the server permission registry: namespaced identifiers plus their
 * display metadata, and the backend-owned label translations. Available to
 * every authenticated account so player-facing capability labels render
 * without admin privileges.
 */
export const permissionService = {
	list: () =>
		api.get<{ permissions: AdminPermissionInfo[] }>("/me/permissions"),
	localizations: (locale: string) =>
		api.get<PermissionLocalizationBundle>(
			withQuery("/me/permissions/localizations", { locale }),
		),
};
