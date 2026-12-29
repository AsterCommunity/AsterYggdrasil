import { adminPaths } from "@/router/routePaths";
import type { PermissionId } from "@/types/api";

export const OPERATOR_SCOPES = [
	"com.astercosm.yggdrasil.permission.admin.overview",
	"com.astercosm.yggdrasil.permission.admin.users",
	"com.astercosm.yggdrasil.permission.admin.profiles",
	"com.astercosm.yggdrasil.permission.admin.texture_library",
	"com.astercosm.yggdrasil.permission.admin.audit",
	"com.astercosm.yggdrasil.permission.admin.tasks",
] as const satisfies readonly PermissionId[];

/** The operator scope of each admin page; a page not listed (the settings, the session forward
 * servers, external sign-in) is for administrators only. */
export const ADMIN_NAV_SCOPE_BY_PATH = {
	[adminPaths.overview]: "com.astercosm.yggdrasil.permission.admin.overview",
	[adminPaths.users]: "com.astercosm.yggdrasil.permission.admin.users",
	[adminPaths.userInvitations]:
		"com.astercosm.yggdrasil.permission.admin.users",
	[adminPaths.userGroups]: "com.astercosm.yggdrasil.permission.admin.users",
	[adminPaths.textureLibrary]:
		"com.astercosm.yggdrasil.permission.admin.texture_library",
	[adminPaths.textureLibraryDetail]:
		"com.astercosm.yggdrasil.permission.admin.texture_library",
	[adminPaths.textureLibraryReviews]:
		"com.astercosm.yggdrasil.permission.admin.texture_library",
	[adminPaths.textureLibraryReports]:
		"com.astercosm.yggdrasil.permission.admin.texture_library",
	[adminPaths.textureLibraryTags]:
		"com.astercosm.yggdrasil.permission.admin.texture_library",
	[adminPaths.audit]: "com.astercosm.yggdrasil.permission.admin.audit",
	[adminPaths.tasks]: "com.astercosm.yggdrasil.permission.admin.tasks",
	[adminPaths.about]: "com.astercosm.yggdrasil.permission.admin.overview",
	[adminPaths.userDetail]: "com.astercosm.yggdrasil.permission.admin.users",
	[adminPaths.minecraftProfiles]:
		"com.astercosm.yggdrasil.permission.admin.profiles",
	[adminPaths.minecraftProfile]:
		"com.astercosm.yggdrasil.permission.admin.profiles",
} as const satisfies Record<string, PermissionId>;

/**
 * Pre-migration short names for the built-in admin-area scopes. Cached
 * users written before the namespaced identifier rollout are upgraded to
 * the full ids instead of being silently dropped on load.
 */
export const LEGACY_OPERATOR_SCOPE_IDS: Readonly<Record<string, PermissionId>> =
	{
		overview: "com.astercosm.yggdrasil.permission.admin.overview",
		users: "com.astercosm.yggdrasil.permission.admin.users",
		profiles: "com.astercosm.yggdrasil.permission.admin.profiles",
		texture_library: "com.astercosm.yggdrasil.permission.admin.texture_library",
		audit: "com.astercosm.yggdrasil.permission.admin.audit",
		tasks: "com.astercosm.yggdrasil.permission.admin.tasks",
	};

export function hasOperatorScope(
	scopes: readonly PermissionId[] | null | undefined,
	scope: PermissionId,
) {
	return scopes?.includes(scope) ?? false;
}

export function firstAdminPathForScopes(scopes: readonly PermissionId[]) {
	for (const scope of OPERATOR_SCOPES) {
		if (!scopes.includes(scope)) continue;
		switch (scope) {
			case "com.astercosm.yggdrasil.permission.admin.overview":
				return adminPaths.overview;
			case "com.astercosm.yggdrasil.permission.admin.users":
				return adminPaths.users;
			case "com.astercosm.yggdrasil.permission.admin.profiles":
				return adminPaths.minecraftProfiles;
			case "com.astercosm.yggdrasil.permission.admin.texture_library":
				return adminPaths.textureLibrary;
			case "com.astercosm.yggdrasil.permission.admin.audit":
				return adminPaths.audit;
			case "com.astercosm.yggdrasil.permission.admin.tasks":
				return adminPaths.tasks;
		}
	}
	return null;
}
